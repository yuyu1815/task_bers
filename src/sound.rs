//! The output picker and master volume never start audio I/O. Optional,
//! per-app routes and permission checks stay on the mixer's HAL worker.
mod apps;
mod hal;
mod mixer;
mod probe;
mod render;
mod route;
pub use apps::Source;
#[cfg(debug_assertions)]
pub(crate) use hal::UNSUPPORTED;
#[cfg(debug_assertions)]
pub(crate) const FAILED: &str = hal::FAILED.message();
pub use mixer::Mixer;
pub use probe::{Permission, check_mixer};
use std::ffi::c_void;
pub use tenbar::model::AppVolume as Level;
pub(crate) const ORIGINAL_VOLUME: &str = "一部の音は元の音量に戻りました";

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}
#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectIsPropertySettable(id: u32, at: &Address, settable: *mut u8) -> i32;
    fn AudioObjectGetPropertyDataSize(
        id: u32,
        at: &Address,
        q_len: u32,
        q: *const c_void,
        len: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        id: u32,
        at: &Address,
        q_len: u32,
        q: *const c_void,
        len: *mut u32,
        out: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        id: u32,
        at: &Address,
        q_len: u32,
        q: *const c_void,
        len: u32,
        data: *const c_void,
    ) -> i32;
}
fn writable(device: u32, key: &Address) -> bool {
    let mut ok = 0;
    unsafe { AudioObjectIsPropertySettable(device, key, &mut ok) == 0 && ok != 0 }
}
fn addr(sel: &[u8; 4], scope: &[u8; 4]) -> Address {
    Address {
        selector: u32::from_be_bytes(*sel),
        scope: u32::from_be_bytes(*scope),
        element: 0,
    }
}
fn get(device: u32, key: &Address) -> Option<u32> {
    let mut out = 0u32;
    let mut size = 4;
    let err = unsafe {
        AudioObjectGetPropertyData(
            device,
            key,
            0,
            std::ptr::null(),
            &mut size,
            (&mut out as *mut u32).cast(),
        )
    };
    (err == 0 && size == 4).then_some(out)
}
pub fn device() -> Option<u32> {
    get(1, &addr(b"dOut", b"glob")).filter(|id| *id != 0)
}
pub fn read() -> Option<(f32, bool)> {
    read_at(device()?)
}
pub fn read_at(dev: u32) -> Option<(f32, bool)> {
    let volume = [b"vmvc", b"volm"].into_iter().find_map(|sel| {
        let key = addr(sel, b"outp");
        get(dev, &key)
            .map(f32::from_bits)
            .filter(|v| v.is_finite() && writable(dev, &key))
    })?;
    let mute = get(dev, &addr(b"mute", b"outp")).unwrap_or(0) != 0;
    Some((volume.clamp(0., 1.), mute))
}
pub fn can_mute(dev: u32) -> bool {
    let key = addr(b"mute", b"outp");
    get(dev, &key).is_some() && writable(dev, &key)
}
pub fn set_at(dev: u32, value: Option<f32>) -> bool {
    if device() != Some(dev) || value.is_some_and(|v| !v.is_finite()) {
        return false;
    }
    let Some((_, mute)) = read_at(dev) else {
        return false;
    };
    let write = |sel, data: u32| unsafe {
        let key = addr(sel, b"outp");
        writable(dev, &key)
            && AudioObjectSetPropertyData(
                dev,
                &key,
                0,
                std::ptr::null(),
                4,
                (&data as *const u32).cast(),
            ) == 0
    };
    if let Some(v) = value {
        let data = v.clamp(0., 1.).to_bits();
        write(b"vmvc", data) || write(b"volm", data)
    } else {
        write(b"mute", u32::from(!mute))
    }
}

// kAudioObjectPropertyName and kAudioDevicePropertyDeviceUID both transfer
// a retained CFString to the caller. NSString is toll-free bridged.
fn text(dev: u32, key: &[u8; 4]) -> Option<String> {
    use objc2_foundation::NSString;
    let mut ptr: *mut NSString = std::ptr::null_mut();
    let mut size = std::mem::size_of_val(&ptr) as u32;
    let err = unsafe {
        AudioObjectGetPropertyData(
            dev,
            &addr(key, b"glob"),
            0,
            std::ptr::null(),
            &mut size,
            std::ptr::addr_of_mut!(ptr).cast(),
        )
    };
    if err != 0 || size != std::mem::size_of_val(&ptr) as u32 {
        return None;
    }
    let s = unsafe { objc2::rc::Retained::from_raw(ptr) }?.to_string();
    (!s.trim().is_empty()).then_some(s)
}
pub fn name(dev: u32) -> Option<String> {
    text(dev, b"lnam").map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[derive(Clone)]
pub struct Output {
    pub id: u32,
    pub name: String,
    // Ephemeral. Held only while the picker is open so an unplugged device
    // cannot be replaced by a different device that reuses its object ID.
    uid: String,
}
impl Output {
    fn available(id: u32) -> Option<Self> {
        if id == 0
            || get(id, &addr(b"livn", b"glob")) != Some(1)
            || get(id, &addr(b"dflt", b"outp")) != Some(1)
        {
            return None;
        }
        let uid = text(id, b"uid ")?;
        // Private playback paths must never appear in the output picker.
        if uid.starts_with(hal::UID_PREFIX) {
            return None;
        }
        Some(Self {
            id,
            name: name(id)?,
            uid,
        })
    }
    fn matches(&self, other: &Self) -> bool {
        self.id == other.id && self.uid == other.uid
    }
    pub fn select(&self) -> bool {
        if !Self::available(self.id).is_some_and(|o| self.matches(&o)) {
            return false;
        }
        if device() == Some(self.id) {
            return true;
        }
        // Change the default playback route only. Never write to volume,
        // mute, input or system-alert properties during a device selection.
        unsafe {
            AudioObjectSetPropertyData(
                1,
                &addr(b"dOut", b"glob"),
                0,
                std::ptr::null(),
                4,
                std::ptr::addr_of!(self.id).cast(),
            ) == 0
        }
    }
    #[cfg(debug_assertions)]
    pub(crate) fn fixture(id: u32, name: &str) -> Self {
        Self {
            id,
            name: name.into(),
            uid: format!("fixture-{id}"),
        }
    }
}
fn ids(id: u32, key: &Address) -> Option<Vec<u32>> {
    let mut n = 0u32;
    let err = unsafe { AudioObjectGetPropertyDataSize(id, key, 0, std::ptr::null(), &mut n) };
    if err != 0 || n > 16384 || !n.is_multiple_of(4) {
        return None;
    }
    if n == 0 {
        return Some(vec![]);
    }
    let mut ids = vec![0u32; (n / 4) as usize];
    let err = unsafe {
        AudioObjectGetPropertyData(
            id,
            key,
            0,
            std::ptr::null(),
            &mut n,
            ids.as_mut_ptr().cast(),
        )
    };
    if err != 0 || !n.is_multiple_of(4) || n as usize > ids.len() * 4 {
        return None;
    }
    ids.truncate((n / 4) as usize);
    Some(ids)
}
pub fn choices() -> Vec<Output> {
    ids(1, &addr(b"dev#", b"glob"))
        .unwrap_or_default()
        .into_iter()
        .filter_map(Output::available)
        .collect()
}
#[test]
fn audio_devices_are_identified_by_live_id_and_uid_not_label() {
    let make = |id, uid: &str, name: &str| Output {
        id,
        name: name.into(),
        uid: uid.into(),
    };
    let current = make(12, "a", "Speaker");
    assert!(current.matches(&make(12, "a", "Speaker 2")));
    assert!(!current.matches(&make(12, "b", "Speaker")));
    assert!(!current.matches(&make(13, "a", "Speaker")));
}
