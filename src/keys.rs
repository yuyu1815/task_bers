//! Listen-only tap for isolated Command releases. Chords use Carbon's
//! registered hotkeys so that unregistered combinations pass through.
use crate::{Event, dispatch};
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::{null, null_mut},
};
use tenbar::model::{Shortcut, SingleWin, WinKey};

type Ptr = *mut c_void;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Start,
    Desktop,
    Number(usize, bool),
    Jump(usize),
    Last(usize),
    Quick,
    Step(bool),
    Tray,
    Search,
    Settings,
    Actions,
    View,
    Calendar,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HotId {
    sig: u32,
    id: u32,
}
#[repr(C)]
struct Spec {
    class: u32,
    kind: u32,
}
const SIG: u32 = u32::from_be_bytes(*b"TnBr");

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn RegisterEventHotKey(
        code: u32,
        mods: u32,
        id: HotId,
        target: Ptr,
        flags: u32,
        out: *mut Ptr,
    ) -> i32;
    fn UnregisterEventHotKey(handle: Ptr) -> i32;
    fn GetApplicationEventTarget() -> Ptr;
    fn InstallEventHandler(
        target: Ptr,
        handler: extern "C" fn(Ptr, Ptr, Ptr) -> i32,
        count: u32,
        spec: *const Spec,
        data: Ptr,
        out: *mut Ptr,
    ) -> i32;
    fn GetEventParameter(
        event: Ptr,
        name: u32,
        ty: u32,
        actual: *mut u32,
        length: u32,
        size: *mut u32,
        out: Ptr,
    ) -> i32;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGRequestListenEventAccess() -> bool;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGEventTapCreate(
        loc: u32,
        place: u32,
        options: u32,
        mask: u64,
        cb: extern "C" fn(Ptr, u32, Ptr, Ptr) -> Ptr,
        info: Ptr,
    ) -> Ptr;
    fn CGEventTapEnable(tap: Ptr, enabled: bool);
    fn CGEventTapIsEnabled(tap: Ptr) -> bool;
    fn CGEventGetIntegerValueField(event: Ptr, field: u32) -> i64;
    fn CGEventGetFlags(event: Ptr) -> u64;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: Ptr, order: isize) -> Ptr;
    fn CFRunLoopGetMain() -> Ptr;
    fn CFRunLoopAddSource(loop_: Ptr, src: Ptr, mode: Ptr);
    fn CFRelease(obj: *const c_void);
    static kCFRunLoopCommonModes: Ptr;
}
#[derive(Default)]
struct Hook {
    tap: Ptr,
    win: SingleWin,
    side: WinKey,
    keys: Vec<(Ptr, Key)>,
}
thread_local! { static HOOK:RefCell<Hook>=RefCell::new(Hook::default()); }

fn post(key: Key) {
    // Leave the event tap immediately. AppKit runs on the next main-queue turn.
    let action = block2::RcBlock::new(move || dispatch(Event::Key(key)));
    unsafe {
        let main: crate::mac::Id = objc2::msg_send![objc2::class!(NSOperationQueue), mainQueue];
        let _: () = objc2::msg_send![&*main,addOperationWithBlock:&*action];
    }
}

extern "C" fn tap_event(_: Ptr, kind: u32, event: Ptr, _: Ptr) -> Ptr {
    HOOK.with_borrow_mut(|hook| unsafe {
        if kind >= 0xffff_fffe {
            hook.win = SingleWin::default();
            CGEventTapEnable(hook.tap, hook.side != WinKey::Off);
        } else if kind == 12 {
            let code = CGEventGetIntegerValueField(event, 9) as u16;
            let flags = CGEventGetFlags(event);
            let other = flags & ((1 << 17) | (1 << 18) | (1 << 19) | (1 << 23)) != 0;
            if hook
                .win
                .flags(hook.side, code, flags & (1 << 20) != 0, other)
            {
                post(Key::Start);
            }
        } else {
            hook.win.cancel();
        }
    });
    event
}

extern "C" fn hot_event(_: Ptr, event: Ptr, _: Ptr) -> i32 {
    let mut id = HotId::default();
    let status = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            null_mut(),
            8,
            null_mut(),
            (&mut id as *mut HotId).cast(),
        )
    };
    if status != 0 || id.sig != SIG {
        return -9874;
    }
    HOOK.with_borrow_mut(|hook| {
        hook.win.cancel();
        if let Some((_, key)) = hook.keys.get(id.id as usize) {
            post(*key)
        }
    });
    0
}
pub fn init() {
    unsafe {
        let spec = Spec {
            class: u32::from_be_bytes(*b"keyb"),
            kind: 5,
        };
        let status = InstallEventHandler(
            GetApplicationEventTarget(),
            hot_event,
            1,
            &spec,
            null_mut(),
            null_mut(),
        );
        if status != 0 {
            eprintln!("hotkey handler: {status}")
        }
    }
}
pub fn input_access() -> bool {
    unsafe { CGPreflightListenEventAccess() }
}
pub fn refresh(side: WinKey) -> bool {
    let allowed = side != WinKey::Off && (crate::windows::trusted() || input_access());
    let active =
        HOOK.with_borrow(|hook| !hook.tap.is_null() && unsafe { CGEventTapIsEnabled(hook.tap) });
    if allowed == active {
        active
    } else {
        listen(side)
    }
}
pub fn listen(side: WinKey) -> bool {
    HOOK.with_borrow_mut(|hook| unsafe {
        hook.side = side;
        hook.win = SingleWin::default();
        let allowed =
            side != WinKey::Off && (crate::windows::trusted() || CGPreflightListenEventAccess());
        if !hook.tap.is_null() {
            CGEventTapEnable(hook.tap, allowed);
            return allowed && CGEventTapIsEnabled(hook.tap);
        }
        if !allowed {
            return false;
        }
        // Buttons, drag, wheel, key-down and flagsChanged. No character decoding.
        let mask = [1, 3, 6, 7, 10, 12, 22, 25, 27]
            .into_iter()
            .fold(0u64, |m, i| m | (1 << i));
        let port = CGEventTapCreate(1, 0, 1, mask, tap_event, null_mut());
        if port.is_null() {
            return false;
        }
        let src = CFMachPortCreateRunLoopSource(null(), port, 0);
        if src.is_null() {
            CFRelease(port);
            return false;
        }
        CFRunLoopAddSource(CFRunLoopGetMain(), src, kCFRunLoopCommonModes);
        CFRelease(src);
        hook.tap = port;
        CGEventTapIsEnabled(port)
    })
}
// Pass each binding's source to the caller so a conflict can be shown
// next to the exact option. Ctrl+Esc is the only non-optional registration.
fn bindings(extra: &[Shortcut], mut register: impl FnMut(u32, u32, Key, Option<Shortcut>)) {
    register(53, 4096, Key::Start, None);
    const CMD: u32 = 256;
    const SHIFT: u32 = 512;
    const OPTION: u32 = 2048;
    const CTRL: u32 = 4096;
    for shortcut in Shortcut::ALL.into_iter().filter(|s| extra.contains(s)) {
        use Shortcut::*;
        let mut add = |code, mods, key| register(code, mods, key, Some(shortcut));
        match shortcut {
            Numbers | New | Last | Jump => {
                for (i, code) in [18, 19, 20, 21, 23, 22, 26, 28, 25, 29]
                    .into_iter()
                    .enumerate()
                {
                    let (mods, key) = match shortcut {
                        New => (SHIFT, Key::Number(i, true)),
                        Last => (CTRL, Key::Last(i)),
                        Jump => (OPTION, Key::Jump(i)),
                        _ => (0, Key::Number(i, false)),
                    };
                    add(code, CMD | mods, key)
                }
            }
            Desktop => add(2, CMD, Key::Desktop),
            Apps => {
                add(17, CMD, Key::Step(false));
                add(17, CMD | SHIFT, Key::Step(true));
            }
            Tray => add(11, CMD, Key::Tray),
            Find => add(1, CMD, Key::Search),
            Settings => add(34, CMD, Key::Settings),
            Actions => add(0, CMD, Key::Actions),
            Quick => add(7, CMD, Key::Quick),
            View => add(48, CMD, Key::View),
            Calendar => add(2, CMD | OPTION, Key::Calendar),
        }
    }
}
pub fn suspend() {
    listen(WinKey::Off);
    unregister();
}

pub fn command_held() -> bool {
    HOOK.with_borrow(|hook| hook.win.pending())
}

fn unregister() {
    HOOK.with_borrow_mut(|hook| unsafe {
        for (handle, _) in hook.keys.drain(..) {
            UnregisterEventHotKey(handle);
        }
    });
}

pub fn register(extra: &[Shortcut]) -> Vec<Option<Shortcut>> {
    unregister();
    HOOK.with_borrow_mut(|hook| unsafe {
        let mut failed = vec![];
        bindings(extra, |code, mods, key, source| {
            let mut handle = null_mut();
            let id = HotId {
                sig: SIG,
                id: hook.keys.len() as u32,
            };
            if RegisterEventHotKey(code, mods, id, GetApplicationEventTarget(), 0, &mut handle) == 0
            {
                hook.keys.push((handle, key))
            } else {
                failed.push(source)
            }
        });
        failed
    })
}

pub fn request_access() {
    unsafe {
        if !CGPreflightListenEventAccess() {
            CGRequestListenEventAccess();
        }
    }
}

/// Feed private events straight into the callback, never the system event
/// stream. This exercises the CGEvent field numbers and main-queue delivery
/// without installing a global tap or requiring Input Monitoring.
#[cfg(debug_assertions)]
pub(crate) fn check_single_key() {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(source: Ptr, code: u16, down: bool) -> Ptr;
        fn CGEventSetFlags(event: Ptr, flags: u64);
    }
    let send = |kind, code, down| unsafe {
        let e = CGEventCreateKeyboardEvent(null_mut(), code, down);
        assert!(!e.is_null());
        CGEventSetFlags(e, if down { 1 << 20 } else { 0 });
        assert_eq!(tap_event(null_mut(), kind, e, null_mut()), e);
        CFRelease(e);
    };
    let flush = || {
        unsafe {
            let runloop: crate::mac::Id = objc2::msg_send![objc2::class!(NSRunLoop), mainRunLoop];
            let date: crate::mac::Id =
                objc2::msg_send![objc2::class!(NSDate),dateWithTimeIntervalSinceNow:0.04f64];
            let _: () = objc2::msg_send![&*runloop,runUntilDate:&*date];
        }
        crate::QUEUE
            .take()
            .into_iter()
            .filter(|e| matches!(e, Event::Key(Key::Start)))
            .count()
    };
    for code in [54, 55] {
        send(12, code, true);
        assert_eq!(flush(), 0);
        send(12, code, false);
        assert_eq!(flush(), 1);
        send(12, code, true);
        send(10, 8, true);
        send(12, code, false);
        assert_eq!(flush(), 0);
    }
    println!("Verified both Command releases and chord cancellation in the local AppKit queue");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_chords_are_opt_in_distinct_and_identify_their_own_conflicts() {
        let collect = |extra: &[Shortcut]| {
            let mut keys = std::collections::HashMap::new();
            bindings(extra, |code, mods, key, owner| {
                assert!(keys.insert((code, mods), (key, owner)).is_none());
            });
            keys
        };
        let default = collect(&[]);
        assert_eq!(default.len(), 1);
        assert_eq!(default[&(53, 4096)], (Key::Start, None));
        let every = collect(&Shortcut::ALL);
        assert_eq!(every.len(), 51);
        assert_eq!(every[&(48, 256)], (Key::View, Some(Shortcut::View)));
        assert_eq!(
            every[&(2, 256 | 2048)],
            (Key::Calendar, Some(Shortcut::Calendar))
        );
        for choice in Shortcut::ALL {
            let one = collect(&[choice, choice]);
            assert!(one.len() > 1);
            for (code, (key, owner)) in one {
                assert_eq!(every[&code], (key, owner));
                assert!(key == Key::Start || owner == Some(choice));
            }
        }
    }
}
