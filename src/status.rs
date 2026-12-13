//! Tray information comes from local system APIs. No reachability probe,
//! network names, keyboard text, or input history are needed.
mod battery;
pub use battery::Battery;
use block2::{DynBlock, RcBlock};
use objc2::runtime::AnyObject;
use std::{
    ffi::c_void,
    ptr::null,
    sync::atomic::{AtomicU8, Ordering},
};

type Ptr = *const c_void;
#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> Ptr;
    fn nw_path_monitor_set_queue(monitor: Ptr, queue: Ptr);
    fn nw_path_monitor_set_update_handler(monitor: Ptr, callback: &DynBlock<dyn Fn(Ptr)>);
    fn nw_path_monitor_start(monitor: Ptr);
    fn nw_path_monitor_cancel(monitor: Ptr);
    fn nw_path_get_status(path: Ptr) -> i32;
    fn nw_path_uses_interface_type(path: Ptr, kind: i32) -> bool;
    fn nw_release(obj: Ptr);
    fn dispatch_get_global_queue(priority: isize, flags: usize) -> Ptr;
}
static NETWORK: AtomicU8 = AtomicU8::new(0);
pub struct Monitor(Ptr);
impl Monitor {
    pub fn start() -> Option<Self> {
        // Network.framework copies the block. Only a small atomic enum is
        // shared with the UI thread, which samples it on its existing timer.
        unsafe {
            let monitor = nw_path_monitor_create();
            if monitor.is_null() {
                return None;
            }
            let block = RcBlock::new(|path: Ptr| {
                let kind = if nw_path_get_status(path) != 1 {
                    1
                } else if nw_path_uses_interface_type(path, 1) {
                    2
                } else {
                    3
                };
                NETWORK.store(kind, Ordering::Relaxed);
            });
            nw_path_monitor_set_queue(monitor, dispatch_get_global_queue(0, 0));
            nw_path_monitor_set_update_handler(monitor, &block);
            nw_path_monitor_start(monitor);
            Some(Self(monitor))
        }
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe {
            nw_path_monitor_cancel(self.0);
            nw_release(self.0)
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Network {
    Unknown,
    Offline,
    Wifi,
    Connected,
}
impl Network {
    pub fn read() -> Self {
        match NETWORK.load(Ordering::Relaxed) {
            1 => Self::Offline,
            2 => Self::Wifi,
            3 => Self::Connected,
            _ => Self::Unknown,
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Wifi => "wifi",
            Self::Offline => "offline",
            _ => "network",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Offline => "ネットワーク未接続",
            Self::Wifi => "Wi-Fi 接続",
            Self::Connected => "ネットワーク接続",
            Self::Unknown => "ネットワーク",
        }
    }
}
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardInputSource() -> Ptr;
    fn TISGetInputSourceProperty(source: Ptr, key: Ptr) -> Ptr;
    fn TISSelectInputSource(source: Ptr) -> i32;
    fn TISCreateInputSourceList(properties: Ptr, all: u8) -> Ptr;
    static kTISPropertyInputSourceID: Ptr;
    static kTISPropertyLocalizedName: Ptr;
    static kTISPropertyInputSourceCategory: Ptr;
    static kTISCategoryKeyboardInputSource: Ptr;
    static kTISPropertyInputSourceIsSelectCapable: Ptr;
    static kTISPropertyInputSourceIsEnabled: Ptr;
    fn CFRelease(obj: Ptr);
    fn CFEqual(a: Ptr, b: Ptr) -> u8;
    fn CFBooleanGetValue(obj: Ptr) -> u8;
    fn CFArrayGetCount(a: Ptr) -> isize;
    fn CFArrayGetValueAtIndex(a: Ptr, index: isize) -> Ptr;
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Input {
    pub id: String,
    pub name: String,
}
impl Input {
    pub fn label(&self) -> &'static str {
        let id = &self.id;
        if id.contains("Hiragana") || id.ends_with("Japanese") {
            "あ"
        } else if id.contains("Katakana") {
            "カ"
        } else if id.contains("Pinyin") {
            "中"
        } else if id.contains("Korean") {
            "한"
        } else {
            "A"
        }
    }
    fn read(src: Ptr) -> Self {
        let value = |key| unsafe {
            let s = TISGetInputSourceProperty(src, key);
            if s.is_null() {
                String::new()
            } else {
                crate::mac::string(&*s.cast::<AnyObject>())
            }
        };
        unsafe {
            Self {
                id: value(kTISPropertyInputSourceID),
                name: value(kTISPropertyLocalizedName),
            }
        }
    }
    pub fn current() -> Self {
        unsafe {
            let src = TISCopyCurrentKeyboardInputSource();
            if src.is_null() {
                return Self::default();
            }
            let result = Self::read(src);
            CFRelease(src);
            result
        }
    }
    fn each(mut visit: impl FnMut(Ptr, Self)) {
        unsafe {
            let list = TISCreateInputSourceList(null(), 0);
            if list.is_null() {
                return;
            }
            for i in 0..CFArrayGetCount(list) {
                let src = CFArrayGetValueAtIndex(list, i);
                let category = TISGetInputSourceProperty(src, kTISPropertyInputSourceCategory);
                let flag = |key| {
                    let prop = TISGetInputSourceProperty(src, key);
                    !prop.is_null() && CFBooleanGetValue(prop) != 0
                };
                if category.is_null()
                    || CFEqual(category, kTISCategoryKeyboardInputSource) == 0
                    || !flag(kTISPropertyInputSourceIsSelectCapable)
                    || !flag(kTISPropertyInputSourceIsEnabled)
                {
                    continue;
                }
                let source = Self::read(src);
                if !source.id.is_empty() && !source.name.is_empty() {
                    visit(src, source)
                }
            }
            CFRelease(list);
        }
    }
    pub fn available() -> Vec<Self> {
        let mut inputs = vec![];
        Self::each(|_, entry| inputs.push(entry));
        inputs
    }
    pub fn select(id: &str) -> bool {
        let mut selected = false;
        Self::each(|raw, source| {
            if !selected && source.id == id {
                selected = unsafe { TISSelectInputSource(raw) == 0 };
            }
        });
        selected
    }
}
