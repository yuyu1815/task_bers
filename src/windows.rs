//! Only public APIs. Accessibility handles stay on their originating thread. Preview
//! images are retained in memory only while the corresponding flyout exists.
mod area;
mod catalog;
pub mod extras;
mod thumbnail;
use crate::mac::{Id, array, get, ns};
pub use area::WorkArea;
pub use catalog::{for_apps, list};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSSize, NSString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::HashMap, ffi::c_void, ptr::null};
pub use thumbnail::{CaptureError, capture, peek};

type Ptr = *const c_void;
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: &AnyObject) -> bool;
    static kAXTrustedCheckOptionPrompt: *const AnyObject;
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> Ptr;
    fn AXUIElementSetMessagingTimeout(obj: Ptr, time: f32) -> i32;
    fn AXUIElementCopyAttributeValue(obj: Ptr, key: &NSString, out: *mut Ptr) -> i32;
    fn AXUIElementSetAttributeValue(obj: Ptr, key: &NSString, value: Ptr) -> i32;
    fn AXUIElementPerformAction(obj: Ptr, key: &NSString) -> i32;
    fn CFHash(a: Ptr) -> usize;
    fn CFEqual(a: Ptr, b: Ptr) -> u8;
    fn CFArrayGetCount(a: Ptr) -> isize;
    fn CFArrayGetValueAtIndex(a: Ptr, index: isize) -> Ptr;
    fn CFRetain(obj: Ptr) -> Ptr;
    fn CFRelease(obj: Ptr);
    fn CFBooleanGetValue(obj: Ptr) -> u8;
    static kCFBooleanTrue: Ptr;
    static kCFBooleanFalse: Ptr;
    fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut AnyObject;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGImageRetain(image: Ptr) -> Ptr;
    fn CGImageRelease(image: Ptr);
}
#[link(name = "ScreenCaptureKit", kind = "framework")]
unsafe extern "C" {}

pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}
pub fn screen_preflight() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}
// The same check guards UI state and ScreenCaptureKit's asynchronous callbacks.
// A stale preflight must not undo an explicit denial from a capture request.
static DENIED: AtomicBool = AtomicBool::new(false);
pub fn capture_denied() {
    DENIED.store(true, Ordering::Relaxed);
}
pub fn screen_access() -> bool {
    let preflight = screen_preflight();
    let denied = DENIED.load(Ordering::Relaxed);
    let titles_visible = (!preflight || denied) && foreign_title_visible();
    if titles_visible {
        DENIED.store(false, Ordering::Relaxed);
    }
    tenbar::setup::screen_granted(preflight, titles_visible, denied)
}
fn foreign_title_visible() -> bool {
    // Look only for the presence of a name. Never copy or log its contents.
    let Some(list) = (unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(16, 0)) }) else {
        return false;
    };
    let own = std::process::id() as i32;
    array(&list).iter().any(|window| {
        let pid = number(window, "kCGWindowOwnerPID") as i32;
        pid > 0
            && pid != own
            && number(window, "kCGWindowLayer") == 0.
            && get(window, "kCGWindowName").is_some_and(|name| {
                let len: usize = unsafe { msg_send![&*name, length] };
                len > 0
            })
    })
}
pub fn request_screen() {
    unsafe {
        CGRequestScreenCaptureAccess();
    }
}
pub struct Ax(Ptr);
impl Drop for Ax {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}
impl Clone for Ax {
    fn clone(&self) -> Self {
        Self(unsafe { CFRetain(self.0) })
    }
}
impl Ax {
    fn attr(&self, key: &str) -> Option<Ax> {
        unsafe {
            let mut val = null();
            let status = AXUIElementCopyAttributeValue(self.0, &ns(key), &mut val);
            if status == 0 && !val.is_null() {
                Some(Self(val))
            } else {
                None
            }
        }
    }
    fn flag(&self, key: &str) -> bool {
        self.attr(key)
            .is_some_and(|v| unsafe { CFBooleanGetValue(v.0) != 0 })
    }
    pub fn minimize(&self, state: bool) -> bool {
        unsafe {
            AXUIElementSetAttributeValue(
                self.0,
                &ns("AXMinimized"),
                if state {
                    kCFBooleanTrue
                } else {
                    kCFBooleanFalse
                },
            ) == 0
        }
    }
    pub fn raise(&self) -> bool {
        unsafe {
            if self.flag("AXMinimized") {
                self.minimize(false);
            }
            AXUIElementSetAttributeValue(self.0, &ns("AXMain"), kCFBooleanTrue);
            AXUIElementPerformAction(self.0, &ns("AXRaise")) == 0
        }
    }
    pub fn close(&self) -> bool {
        self.attr("AXCloseButton")
            .is_some_and(|b| unsafe { AXUIElementPerformAction(b.0, &ns("AXPress")) == 0 })
    }
    pub fn zoom(&self) -> bool {
        self.attr("AXZoomButton")
            .is_some_and(|b| unsafe { AXUIElementPerformAction(b.0, &ns("AXPress")) == 0 })
    }
}
#[derive(Clone)]
pub struct Window {
    pub ax: Option<Ax>,
    pub title: String,
    pub id: u32,
    pub minimized: bool,
    pub frame: tenbar::layout::Rect,
}
impl Window {
    pub fn token(&self) -> u64 {
        if let Some(ax) = &self.ax {
            unsafe { CFHash(ax.0) as u64 }
        } else {
            u64::from(self.id)
        }
    }
}
fn number(dict: &AnyObject, key: &str) -> f64 {
    get(dict, key).map_or(0., |n| unsafe { msg_send![&*n, doubleValue] })
}
// Match the native `CGImageRef` type encoding used by both AppKit and
// ScreenCaptureKit. This type is never constructed or dereferenced here.
#[repr(C)]
struct CGImage {
    _private: [u8; 0],
}
unsafe impl objc2::encode::RefEncode for CGImage {
    const ENCODING_REF: objc2::encode::Encoding =
        objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("CGImage", &[]));
}
pub struct Image(Ptr);
// SAFETY: CGImage is immutable. A callback transfers one retained reference.
unsafe impl Send for Image {}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe { CGImageRelease(self.0) }
    }
}
impl Image {
    pub fn ns_image(&self) -> Id {
        unsafe {
            let raw: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
            msg_send![raw,initWithCGImage:self.0.cast::<CGImage>(),size:NSSize::new(0.,0.)]
        }
    }
}
pub type Preview = (u32, Result<Image, CaptureError>);
pub fn request_access() {
    unsafe {
        let yes: Id = msg_send![class!(NSNumber),numberWithBool:true];
        let opts: Id = msg_send![class!(NSDictionary),dictionaryWithObject:&*yes,forKey:kAXTrustedCheckOptionPrompt];
        AXIsProcessTrustedWithOptions(&opts);
    }
}

fn window_rect(w: &AnyObject) -> Option<tenbar::layout::Rect> {
    if number(w, "kCGWindowLayer") != 0. {
        return None;
    }
    window_bounds(w)
}
fn window_bounds(w: &AnyObject) -> Option<tenbar::layout::Rect> {
    if number(w, "kCGWindowAlpha") <= 0. {
        return None;
    }
    let b = get(w, "kCGWindowBounds")?;
    let a = tenbar::layout::r(
        number(&b, "X"),
        number(&b, "Y"),
        number(&b, "Width"),
        number(&b, "Height"),
    );
    (a.w >= 60. && a.h >= 40.).then_some(a)
}

#[derive(Default)]
pub struct Overview {
    pub counts: HashMap<i32, usize>,
    pub covered: bool,
    area: Option<crate::mac::DisplayArea>,
    candidates: Vec<area::Candidate>,
}

/// Read only counts and geometry here. The worker receives only numeric
/// candidates from this same on-screen, layer-zero scan, never AX handles.
pub fn overview(
    pid: i32,
    config: &tenbar::model::Config,
    bar: tenbar::layout::Rect,
    ax: bool,
) -> Overview {
    let mut scan = Overview {
        area: crate::mac::quartz_work_area(bar),
        ..Default::default()
    };
    let mut found_front = false;
    if let Some(wins) = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(1 | 16, 0)) } {
        for w in array(&wins) {
            let Some(a) = window_rect(&w) else { continue };
            let owner = number(&w, "kCGWindowOwnerPID") as i32;
            *scan.counts.entry(owner).or_default() += 1;
            let Some(area) = scan.area else { continue };
            let screen = area.screen;
            if owner <= 0
                || owner == std::process::id() as i32
                || a.x >= screen.x + screen.w
                || a.x + a.w <= screen.x
                || a.y >= screen.y + screen.h
                || a.y + a.h <= screen.y
            {
                continue;
            }
            // Only the frontmost window of the active app controls hiding.
            let front = !found_front && owner == pid;
            if front {
                found_front = true;
                scan.covered = if tenbar::layout::covers_display(a, screen) {
                    config.hide_fullscreen
                } else {
                    config.hide_maximized
                        && tenbar::layout::obscured_by_bar(a, area.visible, area.bar)
                };
            }
            if ax
                && let Some(candidate) = area::Candidate::new(
                    config,
                    area,
                    owner,
                    number(&w, "kCGWindowNumber") as u32,
                    a,
                    front,
                )
            {
                scan.candidates.push(candidate);
            }
        }
    }
    scan
}
