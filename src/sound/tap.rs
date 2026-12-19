//! One private, temporary process tap per group of playback clients. A
//! non-muting permission check never echoes its input. Only a verified
//! source can subsequently use CATapMutedWhenTapped, with the same physical
//! output as both clock and destination. No default-device writes.
use super::{AudioObjectGetPropertyData, addr, get, ids, text};
use crate::mac::{Id, ns};
use block2::{DynBlock, RcBlock};
use objc2::{
    available, class, msg_send,
    rc::Allocated,
    runtime::{AnyClass, AnyObject},
};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
};

pub(super) const UID_PREFIX: &str = "dev.yuyu1815.TenBar.mix.";
const UNSUPPORTED: &str = "この出力形式は非対応です";
const FAILED: &str = "機器または収録許可を確認";

type Create = unsafe extern "C" fn(*const AnyObject, *mut u32) -> i32;
type Destroy = unsafe extern "C" fn(u32) -> i32;
type Callback =
    DynBlock<dyn Fn(*const c_void, *const c_void, *const c_void, *mut c_void, *const c_void)>;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareCreateAggregateDevice(config: *const AnyObject, id: *mut u32) -> i32;
    fn AudioHardwareDestroyAggregateDevice(id: u32) -> i32;
    fn AudioDeviceCreateIOProcIDWithBlock(
        io: *mut *mut c_void,
        device: u32,
        queue: *mut c_void,
        callback: &Callback,
    ) -> i32;
    fn AudioDeviceDestroyIOProcID(device: u32, io: *mut c_void) -> i32;
    fn AudioDeviceStart(device: u32, io: *mut c_void) -> i32;
    fn AudioDeviceStop(device: u32, io: *mut c_void) -> i32;
}

// Strong references to the 14.2 entry points would prevent TenBar from
// launching on macOS 14.0 and 14.1, even if the mixer were never opened.
fn functions() -> Option<(Create, Destroy)> {
    static API: OnceLock<Option<(Create, Destroy)>> = OnceLock::new();
    *API.get_or_init(resolve)
}

fn resolve() -> Option<(Create, Destroy)> {
    if !available!(macos = 14.2) {
        return None;
    }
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
}

#[derive(Default)]
#[repr(C)]
struct Format {
    sample_rate: f64,
    format: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
impl Format {
    fn stereo_float(&self) -> bool {
        self.sample_rate.is_finite() && self.sample_rate > 0.
            && self.format == u32::from_be_bytes(*b"lpcm")
            // Float, little endian, interleaved.
            && self.flags & (1 | 2 | 4 | 32) == 1
            && self.bytes_per_frame == 8 && self.bits == 32 && self.channels == 2
    }
}

fn rate(device: u32, scope: &[u8; 4]) -> Option<f64> {
    let streams = ids(device, &addr(b"stm#", scope))?;
    let [stream] = streams.as_slice() else {
        return None;
    };
    let mut format = Format::default();
    let size = size_of::<Format>() as u32;
    let mut bytes = size;
    let status = unsafe {
        AudioObjectGetPropertyData(
            *stream,
            &addr(b"sfmt", b"glob"),
            0,
            null(),
            &mut bytes,
            (&raw mut format).cast(),
        )
    };
    (status == 0 && bytes == size && format.stereo_float()).then_some(format.sample_rate)
}

pub(super) fn check(device: u32) -> Result<(), &'static str> {
    functions().ok_or("アプリ別音量は macOS 14.2 以降で使えます")?;
    // Do not attach a microphone, a duplex interface or another aggregate.
    // In particular, never infer which of several inputs is the tap.
    if get(device, &addr(b"clas", b"glob")) == Some(u32::from_be_bytes(*b"aagg"))
        || !ids(device, &addr(b"stm#", b"inpt")).is_some_and(|v| v.is_empty())
        || rate(device, b"outp").is_none()
    {
        return Err("アプリ別音量はステレオ出力専用の機器で使えます");
    }
    Ok(())
}

fn description(processes: &[u32], uid: &str, checking: bool) -> Option<Id> {
    if processes.is_empty() || processes.contains(&0) || uid.is_empty() {
        return None;
    }
    unsafe {
        let objects: Id = msg_send![class!(NSMutableArray), array];
        for &process in processes {
            let number: Id = msg_send![class!(NSNumber), numberWithUnsignedInt: process];
            let _: () = msg_send![&*objects, addObject: &*number];
        }
        let raw: Allocated<AnyObject> = msg_send![AnyClass::get(c"CATapDescription")?, alloc];
        let desc: Option<Id> = msg_send![raw, initWithProcesses: &*objects, andDeviceUID: &*ns(uid), withStream: 0isize];
        let desc = desc?;
        let _: () = msg_send![&*desc, setPrivate: true];
        let _: () = msg_send![&*desc, setExclusive: false];
        let _: () = msg_send![&*desc, setMuteBehavior: if checking {0isize} else {2isize}];
        let _: () = msg_send![&*desc, setName: &*ns("TenBar")];
        Some(desc)
    }
}

fn aggregate(output: &str, tap: &str) -> Id {
    fn put(dict: &AnyObject, key: &str, value: &AnyObject) {
        unsafe {
            let _: () = msg_send![dict, setObject: value, forKey: &*ns(key)];
        }
    }
    unsafe {
        let dict: Id = msg_send![class!(NSMutableDictionary), dictionary];
        let uuid: Id = msg_send![class!(NSUUID), UUID];
        let uuid: Id = msg_send![&*uuid, UUIDString];
        let uid = format!("{UID_PREFIX}{}", crate::mac::string(&uuid));
        let yes: Id = msg_send![class!(NSNumber), numberWithInt: 1i32];
        let no: Id = msg_send![class!(NSNumber), numberWithInt: 0i32];
        put(&dict, "uid", &ns(&uid));
        put(&dict, "name", &ns("TenBar"));
        put(&dict, "private", &yes);
        put(&dict, "stacked", &no);
        put(&dict, "tapautostart", &no);
        put(&dict, "master", &ns(output));
        for (key, id) in [("subdevices", output), ("taps", tap)] {
            let part: Id = msg_send![class!(NSMutableDictionary), dictionary];
            put(&part, "uid", &ns(id));
            if key == "taps" {
                put(&part, "drift", &yes);
            } else {
                put(&part, "channels-in", &no);
            }
            let list: Id = msg_send![class!(NSArray), arrayWithObject: &*part];
            put(&dict, key, &list);
        }
        dict
    }
}

#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *mut f32,
}
#[repr(C)]
struct BufferList {
    count: u32,
    first: Buffer,
}

struct Engine {
    checking: bool,
    target: AtomicU32,
    current: AtomicU32,
    signal: AtomicBool,
    invalid: AtomicBool,
}
impl Engine {
    fn new(gain: Option<u8>) -> Self {
        let bits = scale(gain.unwrap_or(0)).to_bits();
        Self {
            checking: gain.is_none(),
            target: AtomicU32::new(bits),
            current: AtomicU32::new(bits),
            signal: false.into(),
            invalid: false.into(),
        }
    }

    // HAL owns these disjoint buffers for one callback only. Its output is
    // pre-zeroed. No allocation, dispatch, logging or API calls on the I/O thread.
    unsafe fn process(&self, input: *const BufferList, output: *mut BufferList) {
        if input.is_null()
            || output.is_null()
            || unsafe { (*input).count != 1 || (*output).count != 1 }
        {
            self.invalid.store(true, Relaxed);
            return;
        }
        let (src, dst) = unsafe { (&(*input).first, &(*output).first) };
        if src.channels != 2
            || dst.channels != 2
            || src.bytes != dst.bytes
            || !src.bytes.is_multiple_of(8)
            || src.data.is_null()
            || dst.data.is_null()
            || !src.data.is_aligned()
            || !dst.data.is_aligned()
            || src.data.addr().abs_diff(dst.data.addr()) < src.bytes as usize
        {
            self.invalid.store(true, Relaxed);
            return;
        }
        let count = src.bytes as usize / 4;
        let samples = unsafe { std::slice::from_raw_parts(src.data, count) };
        let target = f32::from_bits(self.target.load(Relaxed));
        let heard = if self.checking || target == 0. {
            samples.iter().any(|v| v.is_finite() && *v != 0.)
        } else {
            let out = unsafe { std::slice::from_raw_parts_mut(dst.data, count) };
            let previous = f32::from_bits(self.current.load(Relaxed));
            let frames = (count / 2).min(128) as f32;
            let mut heard = false;
            for (i, (sample, slot)) in samples.iter().zip(out).enumerate() {
                if sample.is_finite() {
                    let step = ((i / 2 + 1) as f32 / frames).min(1.);
                    *slot = (sample * (previous + (target - previous) * step)).clamp(-1., 1.);
                    heard |= *sample != 0.;
                }
            }
            heard
        };
        self.current.store(target.to_bits(), Relaxed);
        if heard {
            self.signal.store(true, Relaxed);
        }
    }
}

fn scale(volume: u8) -> f32 {
    f32::from(volume.min(100)) / 100.
}

pub(super) struct Route {
    tap: u32,
    destroy: Destroy,
    aggregate: u32,
    io: *mut c_void,
    engine: Arc<Engine>,
}

impl Route {
    pub(super) fn start(
        processes: &[u32],
        output: u32,
        uid: &str,
        gain: Option<u8>,
    ) -> Result<Self, &'static str> {
        check(output)?;
        let (create, destroy) = functions().ok_or(UNSUPPORTED)?;
        let desc = description(processes, uid, gain.is_none()).ok_or(UNSUPPORTED)?;
        let mut path = Self {
            tap: 0,
            destroy,
            aggregate: 0,
            io: null_mut(),
            engine: Arc::new(Engine::new(gain)),
        };
        unsafe {
            let bundle: Id = msg_send![class!(NSBundle), mainBundle];
            let reason: Option<Id> = msg_send![&*bundle, objectForInfoDictionaryKey: &*ns("NSAudioCaptureUsageDescription")];
            if reason.is_none() {
                return Err("TenBar.app でお試しください");
            }
            let mut id = 0;
            if create(&*desc, &mut id) != 0 || id == 0 {
                return Err(FAILED);
            }
            path.tap = id;
            let tap_uid = text(path.tap, b"tuid").ok_or(FAILED)?;
            let config = aggregate(uid, &tap_uid);
            let mut aggregate = 0;
            if AudioHardwareCreateAggregateDevice(&*config, &mut aggregate) != 0 || aggregate == 0 {
                return Err(FAILED);
            }
            path.aggregate = aggregate;
            let input = rate(path.aggregate, b"inpt").ok_or(UNSUPPORTED)?;
            if rate(path.aggregate, b"outp") != Some(input) || rate(output, b"outp") != Some(input)
            {
                return Err(UNSUPPORTED);
            }
            let engine = path.engine.clone();
            // Core Audio copies the block and retains it through teardown.
            let callback = RcBlock::new(
                move |_: *const c_void,
                      incoming: *const c_void,
                      _: *const c_void,
                      outgoing: *mut c_void,
                      _: *const c_void| {
                    engine.process(incoming.cast(), outgoing.cast())
                },
            );
            let mut io = null_mut();
            if AudioDeviceCreateIOProcIDWithBlock(&mut io, path.aggregate, null_mut(), &callback)
                != 0
                || io.is_null()
            {
                return Err(FAILED);
            }
            path.io = io;
            if super::device() != Some(output)
                || text(output, b"uid ").as_deref() != Some(uid)
                || AudioDeviceStart(path.aggregate, path.io) != 0
            {
                return Err(FAILED);
            }
        }
        Ok(path)
    }

    pub(super) fn set(&self, gain: u8) {
        self.engine.target.store(scale(gain).to_bits(), Relaxed);
    }

    pub(super) fn signal(&self) -> Result<bool, &'static str> {
        if self.engine.invalid.load(Relaxed) {
            return Err(UNSUPPORTED);
        }
        Ok(self.engine.signal.swap(false, Relaxed))
    }
}

impl Drop for Route {
    fn drop(&mut self) {
        unsafe {
            if !self.io.is_null() {
                AudioDeviceStop(self.aggregate, self.io);
                AudioDeviceDestroyIOProcID(self.aggregate, self.io);
            }
            if self.aggregate != 0 {
                AudioHardwareDestroyAggregateDevice(self.aggregate);
            }
            if self.tap != 0 {
                (self.destroy)(self.tap);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(samples: &mut [f32]) -> BufferList {
        BufferList {
            count: 1,
            first: Buffer {
                channels: 2,
                bytes: size_of_val(samples) as u32,
                data: samples.as_mut_ptr(),
            },
        }
    }

    #[test]
    fn permission_probe_does_not_echo_or_treat_silence_as_authorization() {
        let engine = Engine::new(None);
        let mut out = [0.; 4];
        unsafe {
            engine.process(&stereo(&mut [0., 0., 0., 0.]), &mut stereo(&mut out));
            assert!(!engine.signal.load(Relaxed));
            engine.process(&stereo(&mut [0.1, -0.1, 0.3, -0.3]), &mut stereo(&mut out));
        }
        assert!(engine.signal.load(Relaxed));
        assert_eq!(out, [0.; 4]);
    }

    #[test]
    fn gain_is_independent_preserves_stereo_and_never_boosts() {
        let left = Engine::new(Some(25));
        let right = Engine::new(Some(50));
        let mut input = [1., -1., 0.5, -0.5];
        let source = stereo(&mut input);
        let mut out = [0.; 4];
        unsafe {
            left.process(&source, &mut stereo(&mut out));
        }
        assert_eq!(out, [0.25, -0.25, 0.125, -0.125]);
        unsafe {
            right.process(&source, &mut stereo(&mut out));
        }
        assert_eq!(out, [0.5, -0.5, 0.25, -0.25]);
        left.target.store(0, Relaxed);
        let mut muted = [0.; 4];
        unsafe {
            left.process(&source, &mut stereo(&mut muted));
        }
        assert_eq!(muted, [0.; 4]);
        assert_eq!(input, [1., -1., 0.5, -0.5]);
        assert_eq!(scale(255), 1.);
    }

    #[test]
    fn incompatible_format_or_changed_layout_is_rejected() {
        let mut format = Format {
            format: u32::from_be_bytes(*b"lpcm"),
            sample_rate: 48000.,
            flags: 9,
            bytes_per_frame: 8,
            bits: 32,
            channels: 2,
            ..Default::default()
        };
        assert!(format.stereo_float());
        format.flags |= 32;
        assert!(!format.stereo_float());
        let engine = Engine::new(Some(60));
        let mut out = [0.; 4];
        let mut src = stereo(&mut [1., 1., 1., 1.]);
        src.count = 2;
        unsafe {
            engine.process(&src, &mut stereo(&mut out));
        }
        assert!(engine.invalid.load(Relaxed));
        assert_eq!(out, [0.; 4]);
    }

    #[test]
    fn descriptions_are_private_output_specific_and_never_global() {
        if functions().is_none() {
            return;
        }
        // Build description objects in memory only. No HAL calls create a tap,
        // start I/O or request capture access in these tests.
        objc2::rc::autoreleasepool(|_| {
            assert!(description(&[], "fixture", true).is_none());
            for checking in [true, false] {
                let desc = description(&[21, 22], "fixture", checking).unwrap();
                unsafe {
                    let private: bool = msg_send![&*desc, isPrivate];
                    let exclusive: bool = msg_send![&*desc, isExclusive];
                    let behavior: isize = msg_send![&*desc, isMuted];
                    let device: Id = msg_send![&*desc, deviceUID];
                    let processes: Id = msg_send![&*desc, processes];
                    let count: usize = msg_send![&*processes, count];
                    assert!(private && !exclusive);
                    assert_eq!(count, 2);
                    assert_eq!(behavior, if checking { 0 } else { 2 });
                    assert_eq!(crate::mac::string(&device), "fixture");
                }
            }
            let dict = aggregate("fixture", "demo-tap");
            for (key, expected) in [
                ("private", "1"),
                ("master", "fixture"),
                ("tapautostart", "0"),
            ] {
                let entry: Id = unsafe { msg_send![&*dict, objectForKey:&*ns(key)] };
                assert_eq!(crate::mac::string(&entry), expected);
            }
        });
    }
}
