//! All Core Audio operations used by the mixer run on its worker. The only
//! exception is the C IOProc, which just forwards buffers to render::Client.
use super::{apps, render::Client};
use block2::RcBlock;
use objc2::{
    AllocAnyThread, available,
    rc::Retained,
    runtime::{AnyClass, AnyObject, ProtocolObject},
};
use objc2_core_audio::*;
use objc2_core_audio_types::{
    AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp, kAudioFormatFlagIsFloat,
    kAudioFormatLinearPCM,
};
use objc2_foundation::{
    NSActivityOptions, NSArray, NSBundle, NSDictionary, NSNumber, NSObjectProtocol, NSProcessInfo,
    NSString, NSUUID,
};
use std::{
    cell::RefCell,
    ffi::{CStr, c_void},
    ptr::{NonNull, null},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant},
};

pub(super) const UID_PREFIX: &str = "dev.yuyu1815.TenBar.mix.";
pub(crate) const UNSUPPORTED: &str = "アプリ別音量は macOS 14.2 以降で使えます";
pub(super) const FAILED: Error = Error::Device("音声経路を作成できません");
pub(super) const SYSTEM: u32 = kAudioObjectSystemObject as u32;
pub(super) const GLOBAL: u32 = kAudioObjectPropertyScopeGlobal;
const INPUT: u32 = kAudioObjectPropertyScopeInput;
pub(super) type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    Denied,
    Device(&'static str),
}
impl Error {
    // Supply the failing operation for an otherwise undifferentiated HAL
    // error. Preserve explicit denials and more specific device reasons.
    pub fn context(self, reason: &'static str) -> Self {
        if self == FAILED {
            Self::Device(reason)
        } else {
            self
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::Denied => "音声収録の許可が必要です",
            Self::Device(reason) => reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Device {
    pub id: u32,
    pub uid: String,
    pub rate: Option<f64>,
}
pub(super) struct Tap {
    pub id: u32,
    pub uuid: String,
}

// Keep resource ownership, ordering and recovery in the shared Rust code.
// Tests substitute only the HAL boundary, including its clock.
pub(super) trait Hal {
    type Proc: Copy;
    type Activity;
    fn begin_activity(&self) -> Self::Activity;
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn wait(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
    fn valid(&self) -> bool;
    fn closing(&self) -> bool;
    fn output(&self) -> Option<Device>;
    fn connected(&self, device: &Device) -> bool;
    fn groups(&self) -> Option<Vec<apps::Group>>;
    fn own_process(&self) -> Result<u32>;
    fn create_tap(&self, objects: &[u32], muted: bool) -> Result<Tap>;
    fn retarget(&self, tap: &Tap, objects: &[u32], muted: bool) -> Result<()>;
    fn create_aggregate(&self, output: &Device, tap: &Tap) -> Result<u32>;
    fn set_frames(&self, device: u32, count: u32) -> Result<()>;
    fn inputs(&self, device: u32, needs_tap: bool) -> Option<usize>;
    fn float_output(&self, device: u32) -> bool;
    /// Client stays allocated and exclusively available to the IOProc until
    /// unregister succeeds or the audio service has invalidated every ID.
    unsafe fn register(&self, device: u32, client: NonNull<Client>) -> Result<Self::Proc>;
    fn select_inputs(
        &self,
        device: u32,
        id: Self::Proc,
        count: usize,
        tap: Option<usize>,
    ) -> Result<()>;
    fn start(&self, device: u32, id: Self::Proc) -> Result<()>;
    fn stop(&self, device: u32, id: Self::Proc) -> Result<()>;
    fn unregister(&self, device: u32, id: Self::Proc) -> Result<()>;
    fn destroy_aggregate(&self, device: u32) -> Result<()>;
    fn destroy_tap(&self, tap: &Tap) -> Result<()>;
}

type Create = unsafe extern "C-unwind" fn(*const CATapDescription, *mut u32) -> i32;
type Destroy = unsafe extern "C-unwind" fn(u32) -> i32;

// Never strongly link the 14.2 entry points. The volume and output controls
// must still be available on 14.0 and 14.1.
fn functions() -> Option<(Create, Destroy)> {
    static API: OnceLock<Option<(Create, Destroy)>> = OnceLock::new();
    *API.get_or_init(|| {
        if !available!(macos = 14.2) {
            return None;
        }
        AnyClass::get(c"CATapDescription")?;
        unsafe {
            let create = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"AudioHardwareCreateProcessTap".as_ptr(),
            );
            let destroy = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"AudioHardwareDestroyProcessTap".as_ptr(),
            );
            if create.is_null() || destroy.is_null() {
                return None;
            }
            Some((
                std::mem::transmute::<*mut c_void, Create>(create),
                std::mem::transmute::<*mut c_void, Destroy>(destroy),
            ))
        }
    })
}

pub(super) fn supported() -> bool {
    functions().is_some()
}

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

// Reuse the bounded array reads and CFString ownership rules of the picker.
pub(super) fn objects(id: u32, selector: u32, scope: u32) -> Option<Vec<u32>> {
    super::ids(
        id,
        &super::Address {
            selector,
            scope,
            element: 0,
        },
    )
}
pub(super) fn number(id: u32, selector: u32) -> Option<u32> {
    super::get(
        id,
        &super::Address {
            selector,
            scope: GLOBAL,
            element: 0,
        },
    )
}
pub(super) fn string(id: u32, selector: u32) -> Option<String> {
    super::text(id, &selector.to_be_bytes())
}

// Used only for primitive numbers and the all-numeric ASBD.
unsafe fn read<T: Copy>(id: u32, selector: u32, qualifier: Option<&i32>) -> Option<T> {
    let mut value = std::mem::MaybeUninit::<T>::uninit();
    let mut size = size_of::<T>() as u32;
    let (len, data) = qualifier.map_or((0, null()), |v| {
        (size_of_val(v) as u32, (&raw const *v).cast())
    });
    let status = unsafe {
        AudioObjectGetPropertyData(
            id,
            NonNull::from(&mut address(selector, GLOBAL)),
            len,
            data,
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0 && size as usize == size_of::<T>()).then(|| unsafe { value.assume_init() })
}
fn status(code: i32) -> Result<()> {
    if code == 0 {
        Ok(())
    } else if code == kAudioDevicePermissionsError {
        Err(Error::Denied)
    } else {
        Err(FAILED)
    }
}
fn write(id: u32, selector: u32, scope: u32, value: &mut [u8]) -> Result<()> {
    status(unsafe {
        AudioObjectSetPropertyData(
            id,
            NonNull::from(&mut address(selector, scope)),
            0,
            null(),
            value.len() as u32,
            NonNull::from(value).cast(),
        )
    })
}

fn tap_description(
    objects: &[u32],
    uuid: &NSUUID,
    muted: bool,
) -> Result<Retained<CATapDescription>> {
    if objects.is_empty() || objects.contains(&0) {
        return Err(FAILED);
    }
    let ids: Vec<_> = objects.iter().map(|&id| NSNumber::new_u32(id)).collect();
    unsafe {
        let description = CATapDescription::initStereoMixdownOfProcesses(
            CATapDescription::alloc(),
            &NSArray::from_retained_slice(&ids),
        );
        description.setUUID(uuid);
        description.setName(&NSString::from_str("TenBar"));
        description.setPrivate(true);
        description.setMuteBehavior(if muted {
            CATapMuteBehavior::Muted
        } else {
            CATapMuteBehavior::Unmuted
        });
        Ok(description)
    }
}

fn key(key: &CStr) -> Retained<NSString> {
    NSString::from_str(&key.to_string_lossy())
}

// Smorza / PrivateAggregateDevice.make, with one physical destination.
fn composition(output: &str, uuid: &str) -> Retained<NSDictionary<NSString, AnyObject>> {
    let yes = NSNumber::new_bool(true);
    let no = NSNumber::new_bool(false);
    let output = NSString::from_str(output);
    let sub = NSDictionary::<NSString, AnyObject>::from_slices(
        &[&*key(kAudioSubDeviceUIDKey)],
        &[output.as_ref()],
    );
    let tap_id = NSString::from_str(uuid);
    let tap = NSDictionary::<NSString, AnyObject>::from_slices(
        &[
            &*key(kAudioSubTapUIDKey),
            &*key(kAudioSubTapDriftCompensationKey),
        ],
        &[tap_id.as_ref(), yes.as_ref()],
    );
    let subs = NSArray::from_slice(&[&*sub]);
    let taps = NSArray::from_slice(&[&*tap]);
    let uid = NSString::from_str(&format!("{UID_PREFIX}{}", NSUUID::new().UUIDString()));
    let name = NSString::from_str("TenBar");
    NSDictionary::from_slices(
        &[
            &*key(kAudioAggregateDeviceNameKey),
            &*key(kAudioAggregateDeviceUIDKey),
            &*key(kAudioAggregateDeviceMainSubDeviceKey),
            &*key(kAudioAggregateDeviceIsPrivateKey),
            &*key(kAudioAggregateDeviceIsStackedKey),
            &*key(kAudioAggregateDeviceTapAutoStartKey),
            &*key(kAudioAggregateDeviceSubDeviceListKey),
            &*key(kAudioAggregateDeviceTapListKey),
        ],
        &[
            name.as_ref(),
            uid.as_ref(),
            output.as_ref(),
            yes.as_ref(),
            no.as_ref(),
            no.as_ref(),
            subs.as_ref(),
            taps.as_ref(),
        ],
    )
}

unsafe extern "C-unwind" fn io(
    _: u32,
    _: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    _: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>,
    _: NonNull<AudioTimeStamp>,
    context: *mut c_void,
) -> i32 {
    // AudioDeviceCreateIOProcID registered this Box for this proc only.
    unsafe {
        (*context.cast::<Client>()).process(input, output);
    }
    0
}

// mStreamIsOn is a variable-length UInt32 tail. Preserve the ABI's alignment
// and pass the exact length (without the padding at the end of the allocation).
fn stream_usage(
    id: NonNull<c_void>,
    count: usize,
    tap: Option<usize>,
) -> Result<(Vec<usize>, usize)> {
    if !(1..=4096).contains(&count) || tap.is_some_and(|i| i >= count) {
        return Err(FAILED);
    }
    let offset = std::mem::offset_of!(AudioHardwareIOProcStreamUsage, mStreamIsOn);
    let size = offset + count * size_of::<u32>();
    let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
    unsafe {
        let p = storage
            .as_mut_ptr()
            .cast::<AudioHardwareIOProcStreamUsage>();
        (*p).mIOProc = id;
        (*p).mNumberStreams = count as u32;
        if let Some(i) = tap {
            *storage
                .as_mut_ptr()
                .cast::<u8>()
                .add(offset)
                .cast::<u32>()
                .add(i) = 1;
        }
    }
    Ok((storage, size))
}

type PropertyBlock = RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>;
pub(super) struct Mac {
    invalidated: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    listeners: Vec<(u32, PropertyBlock)>,
    monitor: RefCell<apps::Monitor>,
}

impl Mac {
    fn check_targets(&self, objects: &[u32], muted: bool) -> Result<()> {
        // A fallback unmute during teardown must still be allowed to run.
        if muted
            && (self.closing()
                || !self.monitor.borrow().current(objects, |id| {
                    self.valid()
                        .then(|| number(id, kAudioProcessPropertyPID))
                        .flatten()
                }))
        {
            return Err(FAILED);
        }
        self.valid().then_some(()).ok_or(FAILED)
    }

    pub fn new(wake: SyncSender<()>, closing: Arc<AtomicBool>) -> Result<Self> {
        if !supported() {
            return Err(Error::Device(UNSUPPORTED));
        }
        let mut mac = Self {
            invalidated: Arc::default(),
            closing,
            listeners: vec![],
            monitor: RefCell::default(),
        };
        for selector in [
            kAudioHardwarePropertyServiceRestarted,
            kAudioHardwarePropertyProcessObjectList,
            kAudioHardwarePropertyDefaultOutputDevice,
            kAudioHardwarePropertyDevices,
        ] {
            let notify = wake.clone();
            let invalidated = mac.invalidated.clone();
            let block: PropertyBlock = RcBlock::new(
                move |n: u32, addresses: NonNull<AudioObjectPropertyAddress>| {
                    let changes =
                        unsafe { std::slice::from_raw_parts(addresses.as_ptr(), n as usize) };
                    if changes.iter().any(|a| a.mSelector == selector) {
                        if selector == kAudioHardwarePropertyServiceRestarted {
                            invalidated.store(true, Ordering::Release);
                        }
                        let _ = notify.try_send(());
                    }
                },
            );
            status(unsafe {
                AudioObjectAddPropertyListenerBlock(
                    SYSTEM,
                    NonNull::from(&mut address(selector, GLOBAL)),
                    None,
                    RcBlock::as_ptr(&block),
                )
            })?;
            mac.listeners.push((selector, block));
        }
        Ok(mac)
    }
}
impl Drop for Mac {
    fn drop(&mut self) {
        for (selector, block) in &self.listeners {
            if !self.valid() {
                break;
            }
            unsafe {
                AudioObjectRemovePropertyListenerBlock(
                    SYSTEM,
                    NonNull::from(&mut address(*selector, GLOBAL)),
                    None,
                    RcBlock::as_ptr(block),
                );
            }
        }
    }
}

fn float_pcm(format: AudioStreamBasicDescription) -> bool {
    format.mFormatID == kAudioFormatLinearPCM
        && format.mFormatFlags & kAudioFormatFlagIsFloat != 0
        && format.mBitsPerChannel == 32
}

pub(super) struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);
impl Drop for Activity {
    fn drop(&mut self) {
        // This is the token returned by the matching beginActivity call.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) }
    }
}

impl Hal for Mac {
    type Proc = AudioDeviceIOProcID;
    type Activity = Activity;

    fn begin_activity(&self) -> Activity {
        Activity(
            NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
                &NSString::from_str("TenBar のアプリ別音量調節"),
            ),
        )
    }

    fn valid(&self) -> bool {
        !self.invalidated.load(Ordering::Acquire)
    }
    fn closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    fn output(&self) -> Option<Device> {
        let id = super::device()?;
        let uid = string(id, kAudioDevicePropertyDeviceUID)?;
        if uid.starts_with(UID_PREFIX) || number(id, kAudioDevicePropertyDeviceIsAlive) != Some(1) {
            return None;
        }
        let rate = unsafe { read::<f64>(id, kAudioDevicePropertyNominalSampleRate, None) }
            .filter(|v| v.is_finite() && *v > 0.);
        Some(Device { id, uid, rate })
    }
    fn connected(&self, device: &Device) -> bool {
        number(device.id, kAudioDevicePropertyDeviceIsAlive) == Some(1)
            && string(device.id, kAudioDevicePropertyDeviceUID).as_ref() == Some(&device.uid)
    }
    fn groups(&self) -> Option<Vec<apps::Group>> {
        self.monitor.borrow_mut().read()
    }
    fn own_process(&self) -> Result<u32> {
        let pid = std::process::id() as i32;
        unsafe {
            read::<u32>(
                SYSTEM,
                kAudioHardwarePropertyTranslatePIDToProcessObject,
                Some(&pid),
            )
        }
        .filter(|&id| id != 0)
        .ok_or(FAILED)
    }

    fn create_tap(&self, objects: &[u32], muted: bool) -> Result<Tap> {
        let (create, _) = functions().ok_or(Error::Device(UNSUPPORTED))?;
        let uuid = NSUUID::new();
        let desc = tap_description(objects, &uuid, muted)?;
        self.check_targets(objects, muted)?;
        let mut id = 0;
        status(unsafe { create(&*desc, &mut id) })?;
        if id == 0 {
            return Err(FAILED);
        }
        Ok(Tap {
            id,
            uuid: uuid.UUIDString().to_string(),
        })
    }
    fn retarget(&self, tap: &Tap, objects: &[u32], muted: bool) -> Result<()> {
        let uuid = NSUUID::initWithUUIDString(NSUUID::alloc(), &NSString::from_str(&tap.uuid))
            .ok_or(FAILED)?;
        let desc = tap_description(objects, &uuid, muted)?;
        self.check_targets(objects, muted)?;
        // tdsc expects the address of a CATapDescription pointer.
        let mut pointer = Retained::as_ptr(&desc);
        status(unsafe {
            AudioObjectSetPropertyData(
                tap.id,
                NonNull::from(&mut address(kAudioTapPropertyDescription, GLOBAL)),
                0,
                null(),
                size_of_val(&pointer) as u32,
                NonNull::from(&mut pointer).cast(),
            )
        })
    }
    fn create_aggregate(&self, output: &Device, tap: &Tap) -> Result<u32> {
        let dict = composition(&output.uid, &tap.uuid);
        let mut id = 0;
        // NSDictionary and CFDictionary are toll-free bridged.
        status(unsafe {
            AudioHardwareCreateAggregateDevice(
                &*Retained::as_ptr(&dict).cast(),
                NonNull::from(&mut id),
            )
        })?;
        if id == 0 {
            return Err(FAILED);
        }
        Ok(id)
    }
    fn set_frames(&self, device: u32, count: u32) -> Result<()> {
        write(
            device,
            kAudioDevicePropertyBufferFrameSize,
            GLOBAL,
            &mut count.to_ne_bytes(),
        )
    }
    fn inputs(&self, device: u32, needs_tap: bool) -> Option<usize> {
        if needs_tap && objects(device, kAudioAggregateDevicePropertySubTapList, GLOBAL)?.len() != 1
        {
            return None;
        }
        Some(objects(device, kAudioDevicePropertyStreams, INPUT)?.len())
    }
    fn float_output(&self, device: u32) -> bool {
        objects(
            device,
            kAudioDevicePropertyStreams,
            kAudioObjectPropertyScopeOutput,
        )
        .is_some_and(|streams| {
            !streams.is_empty()
                && streams.iter().all(|&stream| {
                    unsafe { read(stream, kAudioStreamPropertyVirtualFormat, None) }
                        .is_some_and(float_pcm)
                })
        })
    }
    unsafe fn register(&self, device: u32, client: NonNull<Client>) -> Result<Self::Proc> {
        let mut id = None;
        status(unsafe {
            AudioDeviceCreateIOProcID(
                device,
                Some(io),
                client.as_ptr().cast(),
                NonNull::from(&mut id),
            )
        })?;
        if id.is_none() {
            return Err(FAILED);
        }
        Ok(id)
    }
    fn select_inputs(
        &self,
        device: u32,
        id: Self::Proc,
        count: usize,
        tap: Option<usize>,
    ) -> Result<()> {
        let proc = NonNull::new(id.ok_or(FAILED)? as *mut c_void).ok_or(FAILED)?;
        let (mut storage, size) = stream_usage(proc, count, tap)?;
        let bytes = unsafe { std::slice::from_raw_parts_mut(storage.as_mut_ptr().cast(), size) };
        write(device, kAudioDevicePropertyIOProcStreamUsage, INPUT, bytes)
    }
    fn start(&self, device: u32, id: Self::Proc) -> Result<()> {
        status(unsafe { AudioDeviceStart(device, id) })
    }
    fn stop(&self, device: u32, id: Self::Proc) -> Result<()> {
        status(unsafe { AudioDeviceStop(device, id) })
    }
    fn unregister(&self, device: u32, id: Self::Proc) -> Result<()> {
        status(unsafe { AudioDeviceDestroyIOProcID(device, id) })
    }
    fn destroy_aggregate(&self, device: u32) -> Result<()> {
        status(unsafe { AudioHardwareDestroyAggregateDevice(device) })
    }
    fn destroy_tap(&self, tap: &Tap) -> Result<()> {
        let (_, destroy) = functions().ok_or(Error::Device(UNSUPPORTED))?;
        status(unsafe { destroy(tap.id) })
    }
}

pub(super) fn bundled() -> bool {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("NSAudioCaptureUsageDescription"))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_permission_error_reports_denial() {
        assert_eq!(status(0), Ok(()));
        assert_eq!(status(kAudioDevicePermissionsError), Err(Error::Denied));
        for code in [
            kAudioHardwareBadDeviceError,
            kAudioHardwareNotReadyError,
            -1,
        ] {
            assert_eq!(status(code), Err(FAILED));
        }
    }

    #[test]
    fn input_flags_use_the_native_offset_and_leave_only_the_last_stream_enabled() {
        let proc = NonNull::<u8>::dangling().cast();
        for (count, tap, expected) in [
            (3, Some(2), vec![0, 0, 1]),
            (1, None, vec![0]),
            (4, None, vec![0; 4]),
        ] {
            let (words, bytes) = stream_usage(proc, count, tap).unwrap();
            let header = words.as_ptr().cast::<AudioHardwareIOProcStreamUsage>();
            let flags = unsafe {
                assert_eq!((*header).mIOProc, proc);
                assert_eq!((*header).mNumberStreams as usize, count);
                std::slice::from_raw_parts((&raw const (*header).mStreamIsOn).cast::<u32>(), count)
            };
            assert_eq!(flags, expected);
            assert_eq!(bytes, size_of::<usize>() + 4 + 4 * count);
        }
        assert!(stream_usage(proc, 0, None).is_err());
        assert!(stream_usage(proc, 1, Some(1)).is_err());
    }

    #[test]
    fn pcm_validation_does_not_impose_stereo_rate_or_interleaving() {
        let mut format = AudioStreamBasicDescription {
            mSampleRate: 44_100.,
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat,
            mBitsPerChannel: 32,
            mBytesPerPacket: 4,
            mFramesPerPacket: 1,
            mBytesPerFrame: 4,
            mChannelsPerFrame: 1,
            mReserved: 0,
        };
        assert!(float_pcm(format));
        format.mFormatFlags |= objc2_core_audio_types::kAudioFormatFlagIsNonInterleaved;
        format.mChannelsPerFrame = 6;
        format.mSampleRate = 48_000.;
        assert!(float_pcm(format));
        assert!(!float_pcm(AudioStreamBasicDescription {
            mFormatID: 0,
            ..format
        }));
        assert!(!float_pcm(AudioStreamBasicDescription {
            mBitsPerChannel: 16,
            ..format
        }));
        assert!(!float_pcm(AudioStreamBasicDescription {
            mFormatFlags: 0,
            ..format
        }));
    }

    #[test]
    fn descriptions_and_dictionary_only_no_hal_objects() {
        // Build plain Objective-C configuration objects in memory, never a tap,
        // aggregate or IOProc. On older systems even the class may not exist.
        if !supported() {
            return;
        }
        objc2::rc::autoreleasepool(|_| {
            let uuid = NSUUID::new();
            assert!(tap_description(&[], &uuid, true).is_err());
            assert!(tap_description(&[0], &uuid, false).is_err());
            for muted in [true, false] {
                let desc = tap_description(&[20, 30], &uuid, muted).unwrap();
                unsafe {
                    assert!(desc.isPrivate() && desc.isMixdown() && !desc.isExclusive());
                    assert_eq!(desc.UUID(), uuid);
                    assert_eq!(desc.processes().count(), 2);
                    assert_eq!(desc.isMuted().0, isize::from(muted));
                }
            }
            let tap = uuid.UUIDString().to_string();
            let dict = composition("output-id", &tap);
            let field = |object: &AnyObject, key| {
                crate::mac::string(&crate::mac::get(object, key).unwrap())
            };
            assert!(field(&dict, "uid").starts_with(UID_PREFIX));
            for (key, value) in [
                ("master", "output-id"),
                ("private", "1"),
                ("stacked", "0"),
                ("tapautostart", "0"),
            ] {
                assert_eq!(field(&dict, key), value);
            }
            let parts = |key| crate::mac::array(&crate::mac::get(&dict, key).unwrap());
            let subs = parts("subdevices");
            let taps = parts("taps");
            assert_eq!((subs.len(), taps.len()), (1, 1));
            assert_eq!(field(&subs[0], "uid"), "output-id");
            assert_eq!(field(&taps[0], "uid"), tap);
            assert_eq!(field(&taps[0], "drift"), "1");
        });
    }
}
