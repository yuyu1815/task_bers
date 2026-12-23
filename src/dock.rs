//! Optional CoreDock SPI. Always keep a route to the public Settings pane.
//! Never write defaults, relaunch the Dock, or change pinning or auto-hide.
use crate::mac::{self, ns};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_foundation::NSString;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
use tenbar::{
    model::{Config, Setup},
    setup::Side,
    storage::Store,
};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesAppValueIsForced(key: &NSString, app: &NSString) -> u8;
    fn CFPreferencesAppSynchronize(app: &NSString) -> u8;
    fn CFPreferencesCopyAppValue(key: &NSString, app: &NSString) -> *mut AnyObject;
    fn CFPreferencesGetAppBooleanValue(key: &NSString, app: &NSString, valid: *mut u8) -> u8;
}

type Get = unsafe extern "C" fn(*mut i32, *mut i32);
type Hidden = unsafe extern "C" fn() -> u8;
type Set = unsafe extern "C" fn(i32, i32);
struct Api {
    get: Get,
    hidden: Hidden,
    set: Option<Set>,
}
impl Api {
    fn shared() -> Option<&'static Self> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            // HIServices is already loaded via ApplicationServices.
            let get = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"CoreDockGetOrientationAndPinning".as_ptr(),
            );
            let hidden = libc::dlsym(libc::RTLD_DEFAULT, c"CoreDockGetAutoHideEnabled".as_ptr());
            if get.is_null() || hidden.is_null() {
                return None;
            }
            let set = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"CoreDockSetOrientationAndPinning".as_ptr(),
            );
            Some(Api {
                get: std::mem::transmute::<*mut libc::c_void, Get>(get),
                hidden: std::mem::transmute::<*mut libc::c_void, Hidden>(hidden),
                set: (!set.is_null()).then(|| std::mem::transmute::<*mut libc::c_void, Set>(set)),
            })
        })
        .as_ref()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dock {
    pub side: Side,
    pub autohide: bool,
    pub managed: bool,
    pub available: bool,
}
impl Dock {
    pub fn movable(self) -> bool {
        self.available && !self.managed
    }
    // Also called by ordinary sampling after the two-second poll ended.
    pub fn observe(self, saved: &mut Setup) {
        if saved.dock_after == Some(self.side as u8) {
            saved.dock_previous = None;
        }
    }

    pub fn read() -> Self {
        let app = ns("com.apple.dock");
        let key = ns("orientation");
        unsafe {
            if let Some(api) = Api::shared() {
                let (mut side, mut pinning) = (0, 0);
                (api.get)(&mut side, &mut pinning);
                if let Some(side) = u8::try_from(side).ok().and_then(Side::from_number) {
                    return Self {
                        side,
                        autohide: (api.hidden)() != 0,
                        managed: CFPreferencesAppValueIsForced(&key, &app) != 0,
                        available: api.set.is_some(),
                    };
                }
            }
            CFPreferencesAppSynchronize(&app);
            let value = Retained::from_raw(CFPreferencesCopyAppValue(&key, &app));
            Self {
                side: Side::from_preference(value.as_deref().map(mac::string).as_deref()),
                autohide: CFPreferencesGetAppBooleanValue(
                    &ns("autohide"),
                    &app,
                    std::ptr::null_mut(),
                ) != 0,
                managed: CFPreferencesAppValueIsForced(&key, &app) != 0,
                available: false,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Feedback {
    #[default]
    Idle,
    Moving,
    Moved,
    Restored,
    Failed,
}

pub struct Pending {
    from: Side,
    to: Side,
    undo: bool,
    previous: Setup,
    deadline: Instant,
}

impl Pending {
    /// Called only from the explicit move / undo buttons. Check the displayed
    /// position and management policy again after the disk write.
    pub fn begin(
        config: &mut Config,
        store: &mut Store,
        displayed: Dock,
        undo: bool,
    ) -> Option<Self> {
        let set = Api::shared()?.set?;
        let current = Dock::read();
        if current != displayed {
            return None;
        }
        let pending = Self::prepare(config, current, undo, |c| store.put(c).is_ok())?;
        if Dock::read() != current {
            if !undo {
                config.setup = pending.previous;
                let _ = store.put(config);
            }
            return None;
        }
        // 0 keeps the current pinning. The SPI returns void, so success
        // must be established separately from the timer, never by sleeping.
        unsafe { set(pending.to as i32, 0) };
        Some(pending)
    }

    fn prepare(
        config: &mut Config,
        dock: Dock,
        undo: bool,
        save: impl FnOnce(&Config) -> bool,
    ) -> Option<Self> {
        if !dock.movable() {
            return None;
        }
        let from = dock.side;
        let to = if undo {
            from.restore(&config.setup)?
        } else {
            from.destination(config.edge)?
        };
        let old = config.setup.clone();
        if !undo {
            config.setup.dock_previous = from.restore(&old).map(|side| side as u8);
            config.setup.dock_before = Some(from as u8);
            config.setup.dock_after = Some(to as u8);
        }
        if !save(config) {
            config.setup = old;
            return None;
        }
        Some(Self {
            from,
            to,
            undo,
            previous: old,
            deadline: Instant::now() + Duration::from_secs(2),
        })
    }

    pub fn verify(&self, dock: Dock, now: Instant, saved: &mut Setup) -> Feedback {
        if dock.side == self.to {
            saved.dock_previous = None;
            if !self.undo {
                return Feedback::Moved;
            }
            saved.dock_before = None;
            saved.dock_after = None;
            Feedback::Restored
        } else if dock.side == self.from && now < self.deadline && dock.movable() {
            Feedback::Moving
        } else {
            // CoreDock returns void. Timing out doesn't cancel the request.
            // The saved destination may still become current after this poll.
            Feedback::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_require_durable_undo_and_post_move_observation_without_calling_coredock() {
        let mut config = Config::default();
        let dock = Dock {
            available: true,
            ..Default::default()
        };
        let moved = Dock {
            side: Side::Left,
            ..dock
        };
        for blocked in [
            Dock::default(),
            Dock {
                managed: true,
                ..dock
            },
            moved,
        ] {
            assert!(Pending::prepare(&mut config, blocked, false, |_| panic!()).is_none());
        }
        assert!(Pending::prepare(&mut config, dock, false, |_| false).is_none());
        assert_eq!(config.setup, Setup::default());
        let prepare = |config: &mut Config| {
            Pending::prepare(config, dock, false, |c| {
                assert_eq!(c.setup.dock_before, Some(2));
                assert_eq!(c.setup.dock_after, Some(3));
                true
            })
            .unwrap()
        };
        let change = prepare(&mut config);
        assert_eq!(
            change.verify(dock, Instant::now(), &mut config.setup),
            Feedback::Moving
        );
        assert_eq!(
            change.verify(dock, change.deadline, &mut config.setup),
            Feedback::Failed
        );
        assert_eq!(
            (config.setup.dock_before, config.setup.dock_after),
            (Some(2), Some(3))
        );
        assert_eq!(dock.side.restore(&config.setup), None);
        assert_eq!(moved.side.restore(&config.setup), Some(Side::Bottom));
        let change = prepare(&mut config);
        assert_eq!(
            change.verify(moved, Instant::now(), &mut config.setup),
            Feedback::Moved
        );
        config.edge = tenbar::model::Edge::Left;
        let second = Pending::prepare(&mut config, moved, false, |_| true).unwrap();
        assert_eq!(
            second.verify(moved, second.deadline, &mut config.setup),
            Feedback::Failed
        );
        assert_eq!(moved.side.restore(&config.setup), Some(Side::Bottom));
        assert_eq!(Side::Right.restore(&config.setup), Some(Side::Left));
        // If CoreDock finishes later, even across a relaunch, only the
        // newly observed move should be undoable from then on.
        let bytes = serde_json::to_vec(&config.setup).unwrap();
        let mut saved: Setup = serde_json::from_slice(&bytes).unwrap();
        moved.observe(&mut saved);
        assert_eq!(moved.side.restore(&saved), Some(Side::Bottom));
        let late = Dock {
            side: Side::Right,
            ..moved
        };
        late.observe(&mut saved);
        assert_eq!(late.side.restore(&saved), Some(Side::Left));
        assert_eq!(moved.side.restore(&saved), None);
        assert!(Pending::prepare(&mut config, dock, true, |_| panic!()).is_none());
        let undo = Pending::prepare(&mut config, moved, true, |_| true).unwrap();
        assert_eq!(
            undo.verify(moved, undo.deadline, &mut config.setup),
            Feedback::Failed
        );
        assert_eq!(moved.side.restore(&config.setup), Some(Side::Bottom));
        assert_eq!(
            undo.verify(dock, Instant::now(), &mut config.setup),
            Feedback::Restored
        );
        assert_eq!(config.setup, Setup::default());
    }
}
