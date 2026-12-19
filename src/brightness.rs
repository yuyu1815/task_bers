//! Optional hardware backlight control. The public IOKit display service
//! isn't published for modern built-in panels. DisplayServices is private,
//! so resolve it at runtime and offer the Displays pane if unavailable.
//! Never dim an unrelated screen or modify the system's color tables.
use std::sync::OnceLock;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsActive(id: u32) -> u32;
}

type Supported = unsafe extern "C" fn(u32) -> bool;
type Read = unsafe extern "C" fn(u32, *mut f32) -> i32;
type Set = unsafe extern "C" fn(u32, f32) -> i32;

struct Backlight {
    supported: Supported,
    read: Read,
    set: Set,
}
impl Backlight {
    fn shared() -> Option<&'static Self> {
        static API: OnceLock<Option<Backlight>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let handle = libc::dlopen(
                c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices"
                    .as_ptr(),
                libc::RTLD_LOCAL | libc::RTLD_LAZY,
            );
            if handle.is_null() {
                return None;
            }
            let supported = libc::dlsym(handle, c"DisplayServicesCanChangeBrightness".as_ptr());
            let read = libc::dlsym(handle, c"DisplayServicesGetBrightness".as_ptr());
            let set = libc::dlsym(handle, c"DisplayServicesSetBrightness".as_ptr());
            if supported.is_null() || read.is_null() || set.is_null() {
                libc::dlclose(handle);
                return None;
            }
            // Keep the framework loaded for as long as the cached pointers.
            Some(Self {
                supported: std::mem::transmute::<*mut libc::c_void, Supported>(supported),
                read: std::mem::transmute::<*mut libc::c_void, Read>(read),
                set: std::mem::transmute::<*mut libc::c_void, Set>(set),
            })
        })
        .as_ref()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Level {
    display: u32,
    pub value: f32,
}
impl Level {
    pub fn sample(configured: u32) -> Option<Self> {
        let api = Backlight::shared()?;
        let display = if configured == 0 {
            unsafe { CGMainDisplayID() }
        } else {
            configured
        };
        let mut value = f32::NAN;
        unsafe {
            if display == 0
                || CGDisplayIsActive(display) == 0
                || !(api.supported)(display)
                || (api.read)(display, &mut value) != 0
            {
                return None;
            }
        }
        (0.0..=1.0)
            .contains(&value)
            .then_some(Self { display, value })
    }
    pub fn adjust(&mut self, configured: u32, value: f32, demo: bool) -> bool {
        if !value.is_finite() {
            return false;
        }
        let value = value.clamp(0.01, 1.);
        if !demo {
            let Some(api) = Backlight::shared() else {
                return false;
            };
            if Self::sample(configured).is_none_or(|v| v.display != self.display)
                || unsafe { (api.set)(self.display, value) != 0 }
            {
                return false;
            }
        }
        self.value = value;
        true
    }
    pub fn fixture() -> Self {
        Self {
            display: 0,
            value: 0.60,
        }
    }
}

#[test]
fn fixture_is_bounded_and_never_uses_hardware() {
    let mut level = Level::fixture();
    assert!(!level.adjust(0, f32::NAN, true));
    assert_eq!(level.value, 0.60);
    assert!(level.adjust(0, 2., true));
    assert_eq!(level.value, 1.);
    assert!(level.adjust(0, -1., true));
    assert!(level.value > 0.);
}
