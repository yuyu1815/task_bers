//! Optional, reversible adjustment of the *focused* maximized window. Never
//! change the Dock, visibleFrame, inactive windows, or the user's other workspaces.
use super::{
    AXUIElementCreateApplication, AXUIElementSetAttributeValue, AXUIElementSetMessagingTimeout, Ax,
    Ptr,
};
use crate::mac::{self, ns};
use std::ffi::c_void;
use tenbar::{
    layout::{self, Rect, r},
    model::Config,
};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXValueCreate(kind: u32, value: Ptr) -> Ptr;
    fn AXValueGetValue(value: Ptr, kind: u32, out: *mut c_void) -> u8;
    fn CFEqual(a: Ptr, b: Ptr) -> u8;
}
impl Ax {
    fn pair(&self, key: &str, kind: u32) -> Option<[f64; 2]> {
        let value = self.attr(key)?;
        let mut pair = [0.; 2];
        // Both CGPoint and CGSize contain exactly two CGFloats on macOS.
        let ok = unsafe { AXValueGetValue(value.0, kind, pair.as_mut_ptr().cast()) };
        (ok != 0).then_some(pair)
    }
    pub(super) fn frame(&self) -> Option<Rect> {
        let [x, y] = self.pair("AXPosition", 1)?;
        let [w, h] = self.pair("AXSize", 2)?;
        Some(r(x, y, w, h))
    }
    fn write_pair(&self, name: &str, kind: u32, pair: [f64; 2]) -> bool {
        unsafe {
            let raw = AXValueCreate(kind, pair.as_ptr().cast());
            if raw.is_null() {
                return false;
            }
            let value = Self(raw);
            AXUIElementSetAttributeValue(self.0, &ns(name), value.0) == 0
        }
    }
    fn position(&self, rect: Rect) -> bool {
        self.write_pair("AXPosition", 1, [rect.x, rect.y])
    }
    fn resize(&self, rect: Rect) -> bool {
        self.write_pair("AXSize", 2, [rect.w, rect.h])
    }
    fn same(&self, other: &Self) -> bool {
        unsafe { CFEqual(self.0, other.0) != 0 }
    }
    fn focused(pid: i32) -> Option<Self> {
        if pid <= 0 || pid == std::process::id() as i32 {
            return None;
        }
        unsafe {
            let raw = AXUIElementCreateApplication(pid);
            if raw.is_null() {
                return None;
            }
            let app = Self(raw);
            AXUIElementSetMessagingTimeout(app.0, 0.08);
            let win = app.attr("AXFocusedWindow")?;
            AXUIElementSetMessagingTimeout(win.0, 0.08);
            if win.flag("AXFullScreen") || win.flag("AXMinimized") {
                return None;
            }
            let role = win.attr("AXSubrole")?;
            if mac::string(&*role.0.cast::<objc2::runtime::AnyObject>()) != "AXStandardWindow" {
                return None;
            }
            Some(win)
        }
    }
}
struct Change {
    target: Ax,
    original: Rect,
    fitted: Rect,
}
impl Change {
    fn restore(self) {
        // Respect moves, manual resizes and later macOS window arrangements.
        if !self
            .target
            .frame()
            .is_some_and(|current| layout::near(current, self.fitted, 2.))
            || self.target.flag("AXFullScreen")
            || self.target.flag("AXMinimized")
        {
            return;
        }
        let moved = self.original.x != self.fitted.x || self.original.y != self.fitted.y;
        if moved && !self.target.position(self.original) {
            return;
        }
        if !self.target.resize(self.original) && moved {
            self.target.position(self.fitted);
        }
    }
}
#[derive(Default)]
pub struct WorkArea {
    changes: Vec<Change>,
    attempted: Option<Ax>,
    bounds: Option<(Rect, Rect)>,
}
impl WorkArea {
    pub fn restore(&mut self) {
        for change in self.changes.drain(..) {
            change.restore()
        }
        self.attempted = None;
        self.bounds = None;
    }
    pub fn update(&mut self, c: &Config, bar: Rect, pid: i32) {
        let Some((visible, bar)) = mac::quartz_work_area(c.display, bar) else {
            return;
        };
        if self.bounds != Some((visible, bar)) {
            self.restore();
            self.bounds = Some((visible, bar))
        }
        let Some(target) = Ax::focused(pid) else {
            return;
        };
        if self.attempted.as_ref().is_some_and(|old| old.same(&target)) {
            return;
        }
        let Some(original) = target.frame() else {
            return;
        };
        let Some(fitted) = layout::fit_maximized(original, visible, bar, c.edge) else {
            return;
        };
        self.attempted = Some(target.clone());
        if !target.resize(fitted) {
            return;
        }
        if (original.x != fitted.x || original.y != fitted.y) && !target.position(fitted) {
            target.resize(original);
            return;
        }
        self.attempted = None;
        self.changes.retain(|v| !v.target.same(&target));
        self.changes.push(Change {
            target,
            original,
            fitted,
        });
    }
}
