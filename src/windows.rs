//! Only public APIs. Accessibility handles stay on their originating thread. Preview
//! images are retained in memory only while the corresponding flyout exists.
mod area;
pub mod extras;
use crate::mac::{Id, array, get, ns, string};
pub use area::WorkArea;
use block2::RcBlock;
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSSize, NSString};
use std::{collections::HashMap, ffi::c_void, ptr::null, sync::mpsc::Sender};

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
pub fn screen_access() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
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
fn visible(pids: &[i32]) -> HashMap<i32, Vec<Window>> {
    unsafe {
        let mut result = HashMap::new();
        let Some(wins) = Retained::from_raw(CGWindowListCopyWindowInfo(1 | 16, 0)) else {
            return result;
        };
        for w in array(&wins) {
            let pid = number(&w, "kCGWindowOwnerPID") as i32;
            if !pids.contains(&pid) {
                continue;
            }
            let Some(bounds) = window_rect(&w) else {
                continue;
            };
            result.entry(pid).or_insert_with(Vec::new).push(Window {
                ax: None,
                title: get(&w, "kCGWindowName").map_or_else(String::new, |s| string(&s)),
                id: number(&w, "kCGWindowNumber") as u32,
                minimized: false,
                frame: bounds,
            });
        }
        result
    }
}

pub fn list(pid: i32) -> Vec<Window> {
    if pid <= 0 {
        return vec![];
    }
    with_accessibility(pid, visible(&[pid]).remove(&pid).unwrap_or_default())
}
pub fn for_apps(pids: &[i32]) -> HashMap<i32, Vec<Window>> {
    let mut result = visible(pids);
    if trusted() {
        for &pid in pids {
            let list = with_accessibility(pid, result.remove(&pid).unwrap_or_default());
            result.insert(pid, list);
        }
    }
    result
}
fn with_accessibility(pid: i32, mut onscreen: Vec<Window>) -> Vec<Window> {
    if !trusted() {
        return onscreen;
    }
    unsafe {
        let handle = AXUIElementCreateApplication(pid);
        if handle.is_null() {
            return onscreen;
        }
        let app = Ax(handle);
        AXUIElementSetMessagingTimeout(handle, 0.12);
        let Some(wins) = app.attr("AXWindows") else {
            return onscreen;
        };
        let mut result = vec![];
        for i in 0..CFArrayGetCount(wins.0).min(100) {
            let w = Ax(CFRetain(CFArrayGetValueAtIndex(wins.0, i)));
            AXUIElementSetMessagingTimeout(w.0, 0.10);
            let title = w
                .attr("AXTitle")
                .map_or_else(String::new, |s| string(&*s.0.cast::<AnyObject>()));
            let minimized = w.flag("AXMinimized");
            let frame = if !minimized && onscreen.len() > 1 {
                w.frame()
            } else {
                None
            };
            let index = onscreen
                .iter()
                .position(|v| {
                    frame.is_some_and(|f| tenbar::layout::near(f, v.frame, 2.))
                        && (v.title == title || v.title.is_empty())
                })
                .or_else(|| onscreen.iter().position(|v| v.title == title))
                .or_else(|| onscreen.iter().position(|v| v.title.is_empty()));
            let mut win = if !minimized && let Some(j) = index {
                onscreen.remove(j)
            } else {
                Window {
                    ax: None,
                    title: String::new(),
                    minimized,
                    id: 0,
                    frame: Default::default(),
                }
            };
            win.ax = Some(w);
            if !title.is_empty() {
                win.title = title
            }
            result.push(win);
        }
        if result.is_empty() {
            return onscreen;
        }
        // AXWindows is not necessarily ordered by recency. Prefer the
        // application's focused window when it still exists.
        if result.len() > 1
            && let Some(focused) = app.attr("AXFocusedWindow")
        {
            result.sort_by_key(|w| w.ax.as_ref().is_none_or(|a| CFEqual(a.0, focused.0) == 0));
        }
        result
    }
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
pub type Preview = (u32, Image);
pub fn capture(wins: &[Window], send: Sender<Preview>) {
    request(wins, send, (440., 280.))
}
pub fn peek(win: &Window, send: Sender<Preview>) {
    request(std::slice::from_ref(win), send, (1920., 1200.))
}
fn request(wins: &[Window], send: Sender<Preview>, limit: (f64, f64)) {
    let wanted: Vec<_> = wins
        .iter()
        .filter(|w| w.id != 0)
        .map(|w| (w.id, (w.frame.w, w.frame.h)))
        .collect();
    if wanted.is_empty() || !screen_access() {
        return;
    }
    let block = RcBlock::new(move |content: *mut AnyObject, _error: *mut AnyObject| {
        if content.is_null() {
            if cfg!(debug_assertions) && !_error.is_null() {
                eprintln!("ScreenCaptureKit: {}", unsafe { string(&*_error) })
            }
            return;
        }
        unsafe {
            let windows: Id = msg_send![content, windows];
            for w in array(&windows) {
                let id: u32 = msg_send![&*w, windowID];
                let Some((_, (width, height))) = wanted.iter().find(|(n, _)| *n == id) else {
                    continue;
                };
                let raw: objc2::rc::Allocated<AnyObject> =
                    msg_send![class!(SCContentFilter), alloc];
                let filter: Id = msg_send![raw,initWithDesktopIndependentWindow:&*w];
                let config: Id = msg_send![class!(SCStreamConfiguration), new];
                let factor = (limit.0 / width).min(limit.1 / height).min(1.);
                let _: () = msg_send![&*config,setWidth:((width*factor) as usize).max(2)];
                let _: () = msg_send![&*config,setHeight:((height*factor) as usize).max(2)];
                let _: () = msg_send![&*config,setShowsCursor:false];
                let tx = send.clone();
                let callback = RcBlock::new(move |img: *const CGImage, _err: *mut AnyObject| {
                    if cfg!(debug_assertions) && !_err.is_null() {
                        eprintln!("ScreenCaptureKit: {}", string(&*_err))
                    }
                    if !img.is_null() {
                        let _ = tx.send((id, Image(CGImageRetain(img.cast()))));
                    }
                });
                let _: () = msg_send![class!(SCScreenshotManager),captureImageWithFilter:&*filter,configuration:&*config,completionHandler:&*callback];
            }
        }
    });
    unsafe {
        let _: () = msg_send![class!(SCShareableContent),getShareableContentExcludingDesktopWindows:true,onScreenWindowsOnly:true,completionHandler:&*block];
    }
}

pub fn request_access() {
    unsafe {
        let yes: Id = msg_send![class!(NSNumber),numberWithBool:true];
        let opts: Id = msg_send![class!(NSDictionary),dictionaryWithObject:&*yes,forKey:kAXTrustedCheckOptionPrompt];
        AXIsProcessTrustedWithOptions(&opts);
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(id: u32) -> objc2_foundation::NSRect;
    fn CGDisplayIsActive(id: u32) -> u32;
}
fn window_rect(w: &AnyObject) -> Option<tenbar::layout::Rect> {
    if number(w, "kCGWindowLayer") != 0. || number(w, "kCGWindowAlpha") <= 0. {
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

/// The idle scan needs only counts and geometry. Never request titles,
/// accessibility objects or images to draw the indicators on the bar.
pub fn overview(pid: i32, display: u32) -> (bool, HashMap<i32, usize>) {
    let mut counts = HashMap::new();
    let mut full = false;
    unsafe {
        let id = if display == 0 || CGDisplayIsActive(display) == 0 {
            CGMainDisplayID()
        } else {
            display
        };
        let screen = crate::mac::bounds(CGDisplayBounds(id));
        if let Some(wins) = Retained::from_raw(CGWindowListCopyWindowInfo(1 | 16, 0)) {
            for w in array(&wins) {
                let Some(a) = window_rect(&w) else { continue };
                let owner = number(&w, "kCGWindowOwnerPID") as i32;
                *counts.entry(owner).or_default() += 1;
                full |= owner == pid && pid > 0 && tenbar::layout::covers_display(a, screen);
            }
        }
    }
    (full, counts)
}
