//! Access only the current system output's public CoreAudio controls.
use std::ffi::c_void;
#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}
#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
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
fn device() -> Option<u32> {
    get(1, &addr(b"dOut", b"glob"))
}
pub fn read() -> Option<(f32, bool)> {
    let dev = device()?;
    let volume = f32::from_bits(
        get(dev, &addr(b"vmvc", b"outp")).or_else(|| get(dev, &addr(b"volm", b"outp")))?,
    );
    let mute = get(dev, &addr(b"mute", b"outp")).unwrap_or(0) != 0;
    Some((volume, mute))
}
pub fn set(value: Option<f32>) -> bool {
    let Some(dev) = device() else { return false };
    let Some((_, mute)) = read() else {
        return false;
    };
    let write = |sel, data: u32| unsafe {
        AudioObjectSetPropertyData(
            dev,
            &addr(sel, b"outp"),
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
