//! Only the requested window, never an entire display or a rectangle of
//! desktop pixels. No AX references or AppKit images cross the callback.
use super::{CGImage, CGImageRetain, Image, Preview, Window, screen_access};
use crate::mac::{Id, array, string};
use block2::RcBlock;
use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};
use std::sync::mpsc::Sender;

pub fn capture(wins: &[(i32, &Window)], send: Sender<Preview>) {
    request(wins, send, (544., 408.))
}

pub fn peek(pid: i32, win: &Window, send: Sender<Preview>) {
    request(&[(pid, win)], send, (1920., 1200.))
}

#[derive(Clone, Copy)]
struct Target {
    pid: i32,
    id: u32,
    width: usize,
    height: usize,
}
impl Target {
    fn new(pid: i32, win: &Window, limit: (f64, f64)) -> Option<Self> {
        let (w, h) = (win.frame.w, win.frame.h);
        if pid <= 0 || win.id == 0 || !w.is_finite() || !h.is_finite() || w < 1. || h < 1. {
            return None;
        }
        let factor = (limit.0 / w).min(limit.1 / h).min(1.);
        Some(Self {
            pid,
            id: win.id,
            width: (w * factor).round().max(2.) as usize,
            height: (h * factor).round().max(2.) as usize,
        })
    }
}

fn request(wins: &[(i32, &Window)], send: Sender<Preview>, limit: (f64, f64)) {
    let wanted: Vec<_> = wins
        .iter()
        .filter_map(|&(pid, w)| Target::new(pid, w, limit))
        .collect();
    if wanted.is_empty() || !screen_access() {
        return;
    }
    let block = RcBlock::new(move |content: *mut AnyObject, error: *mut AnyObject| {
        if content.is_null() {
            if cfg!(debug_assertions) && !error.is_null() {
                eprintln!("ScreenCaptureKit: {}", unsafe { string(&*error) });
            }
            return;
        }
        if !screen_access() {
            return;
        }
        unsafe {
            let windows: Id = msg_send![content, windows];
            for w in array(&windows) {
                let id: u32 = msg_send![&*w, windowID];
                let Some(target) = wanted.iter().find(|v| v.id == id) else {
                    continue;
                };
                let owner: Option<Id> = msg_send![&*w, owningApplication];
                let Some(owner) = owner else { continue };
                let pid: i32 = msg_send![&*owner, processID];
                if pid != target.pid {
                    continue;
                }
                let raw: Allocated<AnyObject> = msg_send![class!(SCContentFilter), alloc];
                let filter: Id = msg_send![raw,initWithDesktopIndependentWindow:&*w];
                let config: Id = msg_send![class!(SCStreamConfiguration), new];
                let _: () = msg_send![&*config,setWidth:target.width];
                let _: () = msg_send![&*config,setHeight:target.height];
                let _: () = msg_send![&*config,setShowsCursor:false];
                let _: () = msg_send![&*config,setIgnoreShadowsSingleWindow:true];
                let _: () = msg_send![&*config,setIgnoreGlobalClipSingleWindow:true];
                let tx = send.clone();
                let callback = RcBlock::new(move |img: *const CGImage, err: *mut AnyObject| {
                    if cfg!(debug_assertions) && !err.is_null() {
                        eprintln!("ScreenCaptureKit: {}", string(&*err));
                    }
                    if !img.is_null() && err.is_null() {
                        let _ = tx.send((id, Image(CGImageRetain(img.cast()))));
                    }
                });
                let _: () = msg_send![class!(SCScreenshotManager),captureImageWithFilter:&*filter,configuration:&*config,completionHandler:&*callback];
            }
        }
    });
    unsafe {
        // Stage Manager, minimization and other Spaces can put a matching
        // shareable window outside the on-screen subset.
        let _: () = msg_send![class!(SCShareableContent),getShareableContentExcludingDesktopWindows:true,onScreenWindowsOnly:false,completionHandler:&*block];
    }
}

#[test]
fn target_requires_an_owner_and_window_and_bounds_pixel_dimensions() {
    let mut win = Window {
        ax: None,
        title: String::new(),
        minimized: false,
        id: 7,
        frame: tenbar::layout::r(-200., 100., 2880., 1800.),
    };
    let limit = (544., 408.);
    let target = Target::new(9, &win, limit).unwrap();
    assert_eq!((target.width, target.height), (544, 340));
    win.frame.h = 5760.;
    let target = Target::new(9, &win, limit).unwrap();
    assert_eq!((target.width, target.height), (204, 408));
    assert!(Target::new(0, &win, limit).is_none());
    win.frame.w = f64::NAN;
    assert!(Target::new(9, &win, limit).is_none());
    win.frame.w = 960.;
    win.id = 0;
    assert!(Target::new(9, &win, limit).is_none());
}
