//! Only the requested window, never an entire display or a rectangle of
//! desktop pixels. No AX references or AppKit images cross the callback.
use super::{
    CGImage, CGImageRetain, CGWindowListCopyWindowInfo, Image, Preview, Window, number,
    screen_access,
};
use crate::mac::{Id, array};
use block2::RcBlock;
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::AnyObject,
};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureError {
    InvalidTarget,
    Permission,
    Listing(Option<isize>),
    Unavailable,
    MissingWindow,
    WrongOwner,
    Protected,
    Capture(Option<isize>),
    Timeout,
    Interrupted,
}
impl CaptureError {
    pub fn temporary(self) -> bool {
        matches!(
            self,
            Self::Listing(_)
                | Self::Unavailable
                | Self::Capture(_)
                | Self::Timeout
                | Self::Interrupted
        )
    }
}

// NSError descriptions and userInfo can contain titles and file paths.
fn failure(error: *mut AnyObject, listing: bool) -> CaptureError {
    let code = (!error.is_null()).then(|| unsafe { msg_send![error, code] });
    // SCStreamErrorUserDeclined / SCStreamErrorMissingEntitlements.
    if matches!(code, Some(-3801 | -3803)) || !screen_access() {
        CaptureError::Permission
    } else if listing {
        CaptureError::Listing(code)
    } else {
        CaptureError::Capture(code)
    }
}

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
    fn absent(self, owner: Option<(i32, bool)>) -> CaptureError {
        match owner {
            None => CaptureError::MissingWindow,
            Some((pid, _)) if pid != self.pid => CaptureError::WrongOwner,
            Some((_, false)) => CaptureError::Protected,
            Some(_) => CaptureError::Unavailable,
        }
    }

    // An omission in SCShareableContent can last just one update. Check
    // only that window's Quartz metadata, never its title or desktop pixels.
    fn check_missing(self) -> CaptureError {
        let Some(list) = (unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(8, self.id)) })
        else {
            return CaptureError::Listing(None);
        };
        let owner = array(&list)
            .into_iter()
            .find(|w| number(w, "kCGWindowNumber") as u32 == self.id)
            .map(|w| {
                (
                    number(&w, "kCGWindowOwnerPID") as i32,
                    number(&w, "kCGWindowSharingState") > 0.,
                )
            });
        self.absent(owner)
    }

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
    let mut wanted = Vec::new();
    for &(pid, window) in wins {
        if let Some(target) = Target::new(pid, window, limit) {
            wanted.push(target);
        } else {
            let _ = send.send((window.id, Err(CaptureError::InvalidTarget)));
        }
    }
    if wanted.is_empty() {
        return;
    }
    if !screen_access() {
        for target in wanted {
            let _ = send.send((target.id, Err(CaptureError::Permission)));
        }
        return;
    }
    let block = RcBlock::new(move |content: *mut AnyObject, error: *mut AnyObject| {
        if content.is_null() || !error.is_null() || !screen_access() {
            let reason = failure(error, true);
            for target in &wanted {
                let _ = send.send((target.id, Err(reason)));
            }
            return;
        }
        unsafe {
            let windows: Id = msg_send![content, windows];
            let mut missing = wanted.clone();
            for w in array(&windows) {
                if missing.is_empty() {
                    break;
                }
                let id: u32 = msg_send![&*w, windowID];
                let Some(i) = missing.iter().position(|target| target.id == id) else {
                    continue;
                };
                let target = missing.swap_remove(i);
                let owner: Option<Id> = msg_send![&*w, owningApplication];
                let pid: Option<i32> = owner.map(|owner| msg_send![&*owner, processID]);
                if pid != Some(target.pid) {
                    let _ = send.send((id, Err(CaptureError::WrongOwner)));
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
                    let result = if img.is_null() || !err.is_null() {
                        Err(failure(err, false))
                    } else if !screen_access() {
                        Err(CaptureError::Permission)
                    } else {
                        Ok(Image(CGImageRetain(img.cast())))
                    };
                    let _ = tx.send((id, result));
                });
                let _: () = msg_send![class!(SCScreenshotManager),captureImageWithFilter:&*filter,configuration:&*config,completionHandler:&*callback];
            }
            for target in missing {
                let _ = send.send((target.id, Err(target.check_missing())));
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
fn a_missing_shareable_entry_can_be_temporary_but_a_closed_window_cannot() {
    let target = Target {
        pid: 77,
        id: 4,
        width: 256,
        height: 144,
    };
    assert!(target.absent(Some((77, true))).temporary());
    assert_eq!(target.absent(None), CaptureError::MissingWindow);
    assert_eq!(target.absent(Some((99, true))), CaptureError::WrongOwner);
    assert!(!target.absent(Some((77, false))).temporary());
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
