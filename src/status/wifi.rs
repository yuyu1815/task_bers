//! CoreWLAN queries and changes run in sequence, off the AppKit thread.
//! Names stay in memory for the open flyout. Joining and credentials belong
//! to System Settings. Never log a network, an NSError or the results.
use crate::mac::{self, Id};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSString;
use std::{
    collections::HashSet,
    ptr,
    sync::{OnceLock, mpsc},
};

#[link(name = "CoreWLAN", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreLocation", kind = "framework")]
unsafe extern "C" {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Ask,
    Blocked,
    Granted,
}

// A permission sheet can outlive the panel. Retain the manager on the
// main thread without ever requesting a location or starting updates.
thread_local! {
    static MANAGER: Id = unsafe { msg_send![class!(CLLocationManager), new] };
}

pub fn access() -> Access {
    MANAGER.with(|manager| {
        let status: i32 = unsafe { msg_send![&**manager, authorizationStatus] };
        match status {
            0 => Access::Ask,
            3 | 4 => Access::Granted,
            _ => Access::Blocked,
        }
    })
}

/// Called only for the explicit permission button in the Wi-Fi flyout.
pub fn request_access() -> bool {
    unsafe {
        let bundle: Id = msg_send![class!(NSBundle), mainBundle];
        for key in [
            "NSLocationUsageDescription",
            "NSLocationWhenInUseUsageDescription",
        ] {
            let value: Option<Id> = msg_send![&*bundle, objectForInfoDictionaryKey:&*mac::ns(key)];
            if value.is_none() {
                // Never issue a privacy request from an unbundled binary.
                return false;
            }
        }
        if access() != Access::Ask {
            return false;
        }
        let _: () = msg_send![&*mac::app(), activateIgnoringOtherApps:true];
        MANAGER.with(|manager| {
            let _: () = msg_send![&**manager, requestWhenInUseAuthorization];
        });
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Security {
    Open,
    Protected,
    Unknown,
}
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub signal: isize,
    pub security: Security,
    pub current: bool,
}
impl Entry {
    pub fn label(&self) -> String {
        // Keep the original for comparison, but do not let layout or bidi
        // controls in an SSID move the text outside its own label.
        self.name.replace(
            |c: char| {
                c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            },
            "�",
        )
    }
    pub fn bars(&self) -> usize {
        match self.signal {
            -56..=-1 => 3,
            -70..=-57 => 2,
            -100..=-71 => 1,
            _ => 0,
        }
    }

    fn current(interface: &AnyObject) -> Option<Self> {
        let name = ssid(interface)?;
        let security: isize = unsafe { msg_send![interface, security] };
        Some(Self {
            name,
            signal: unsafe { msg_send![interface, rssiValue] },
            security: match security {
                0 => Security::Open,
                1..=15 => Security::Protected,
                _ => Security::Unknown,
            },
            current: true,
        })
    }
    fn nearby(network: &AnyObject) -> Option<Self> {
        let name = ssid(network)?;
        let supports = |kind: isize| unsafe { msg_send![network, supportsSecurity:kind] };
        Some(Self {
            name,
            signal: unsafe { msg_send![network, rssiValue] },
            security: if supports(0) {
                Security::Open
            } else if (1..=15).any(supports) {
                Security::Protected
            } else {
                Security::Unknown
            },
            current: false,
        })
    }
}

fn ssid(object: &AnyObject) -> Option<String> {
    let value: Option<Retained<NSString>> = unsafe { msg_send![object, ssid] };
    let name = value?.to_string();
    (!name.trim().is_empty() && name != "<redacted>").then_some(name)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Checking,
    Scanning,
    Ready,
    NoAdapter,
    Off,
    Permission,
    Restricted,
    Unnamed,
    Failed,
}
#[derive(Default)]
pub struct Snapshot {
    pub state: State,
    pub entries: Vec<Entry>,
    pub error: Option<&'static str>,
}
impl Snapshot {
    fn state(state: State) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }
    pub fn power(&self) -> Option<bool> {
        match self.state {
            State::NoAdapter | State::Checking => None,
            State::Off => Some(false),
            _ => Some(true),
        }
    }

    // A single SSID can have many radios. Keep its strongest signal and
    // avoid conflating open and protected networks with the same name.
    fn merge(&mut self, mut nearby: Vec<Entry>) {
        nearby.sort_by(|a, b| {
            let strength = |s: isize| if s < 0 { s } else { isize::MIN };
            strength(b.signal)
                .cmp(&strength(a.signal))
                .then_with(|| a.name.cmp(&b.name))
        });
        self.entries.extend(nearby);
        let mut seen = HashSet::new();
        self.entries
            .retain(|e| seen.insert((e.name.clone(), e.security)));
    }
}

pub enum Request {
    List,
    Disconnect(String),
    Power(bool),
}
struct Job {
    request: Request,
    access: Access,
    reply: mpsc::Sender<Snapshot>,
}

pub fn submit(request: Request, access: Access) -> mpsc::Receiver<Snapshot> {
    // Reopening the panel cannot create overlapping scans. Each request
    // owns a fresh reply channel, so stale results never reach a new panel.
    static WORKER: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (send, receive) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new()
            .name("Wi-Fi".into())
            .spawn(move || {
                for job in receive {
                    objc2::rc::autoreleasepool(|_| {
                        if job.reply.send(Snapshot::default()).is_ok() {
                            let value = job.run();
                            let _ = job.reply.send(value);
                        }
                    });
                }
            });
        send
    });
    let (reply, receive) = mpsc::channel();
    let _ = worker.send(Job {
        request,
        access,
        reply,
    });
    receive
}

fn matches_current(access: Access, expected: &str, read: impl FnOnce() -> Option<String>) -> bool {
    access == Access::Granted && !expected.is_empty() && Some(expected) == read().as_deref()
}

impl Job {
    fn run(&self) -> Snapshot {
        let client: Id = unsafe { msg_send![class!(CWWiFiClient), sharedWiFiClient] };
        let interface: Option<Id> = unsafe { msg_send![&*client, interface] };
        let Some(interface) = interface else {
            return Snapshot::state(State::NoAdapter);
        };
        let mut snapshot = self.read(&interface, self.apply(&interface));
        if snapshot.error.is_none() {
            snapshot.error = match &self.request {
                // disassociate has no return value. Auto-join may also have
                // reconnected the same network while the list was updating.
                Request::Disconnect(name)
                    if snapshot
                        .entries
                        .iter()
                        .any(|e| e.current && e.name == *name) =>
                {
                    Some("切断できませんでした。Wi-Fi 設定をご確認ください")
                }
                Request::Power(on) if snapshot.power() != Some(*on) => {
                    Some("Wi-Fi の切り替えを確認できませんでした")
                }
                _ => None,
            };
        }
        snapshot
    }

    fn apply(&self, interface: &AnyObject) -> Option<&'static str> {
        match &self.request {
            Request::List => {}
            Request::Disconnect(name) => {
                if !matches_current(self.access, name, || ssid(interface)) {
                    return Some("接続先が変わったため、切断を取り消しました");
                }
                unsafe {
                    let _: () = msg_send![interface, disassociate];
                }
            }
            Request::Power(on) => unsafe {
                let powered: bool = msg_send![interface, powerOn];
                if powered != *on {
                    let error = ptr::null_mut::<*mut AnyObject>();
                    let ok: bool = msg_send![interface, setPower:*on, error:error];
                    if !ok {
                        return Some("Wi-Fi の切り替えはシステム設定で行ってください");
                    }
                }
            },
        }
        None
    }

    fn read(&self, interface: &AnyObject, error: Option<&'static str>) -> Snapshot {
        let powered: bool = unsafe { msg_send![interface, powerOn] };
        let mut result = Snapshot {
            error,
            ..Snapshot::default()
        };
        result.state = match (powered, self.access) {
            (false, _) => State::Off,
            (_, Access::Ask) => State::Permission,
            (_, Access::Blocked) => State::Restricted,
            (_, Access::Granted) => State::Scanning,
        };
        if result.state != State::Scanning {
            return result;
        }
        // Show the current connection while the blocking CoreWLAN call runs.
        let mut progress = Snapshot::state(State::Scanning);
        progress.entries.extend(Entry::current(interface));
        if self.reply.send(progress).is_err() {
            return result;
        }
        let networks: Option<Id> = unsafe {
            msg_send![interface, scanForNetworksWithSSID:ptr::null::<AnyObject>(),
                                 error:ptr::null_mut::<*mut AnyObject>()]
        };
        let powered: bool = unsafe { msg_send![interface, powerOn] };
        if !powered {
            result.state = State::Off;
            return result;
        }
        result.entries.extend(Entry::current(interface));
        let Some(networks) = networks else {
            result.state = State::Failed;
            return result;
        };
        let items: Id = unsafe { msg_send![&*networks, allObjects] };
        let items = mac::array(&items);
        let nearby: Vec<_> = items.iter().filter_map(|n| Entry::nearby(n)).collect();
        result.state = if !items.is_empty() && nearby.is_empty() {
            State::Unnamed
        } else {
            State::Ready
        };
        result.merge(nearby);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{runtime::Bool, sel};

    #[test]
    fn macos_method_signatures_without_invoking_the_radio_or_permission_dialog() {
        type Object = *mut AnyObject;
        let interface = class!(CWInterface);
        interface
            .verify_sel::<(Object, *mut Object), Object>(sel!(scanForNetworksWithSSID:error:))
            .unwrap();
        interface
            .verify_sel::<(Bool, *mut Object), Bool>(sel!(setPower:error:))
            .unwrap();
        interface.verify_sel::<(), ()>(sel!(disassociate)).unwrap();
        interface.verify_sel::<(), isize>(sel!(security)).unwrap();
        class!(CWNetwork)
            .verify_sel::<(isize,), Bool>(sel!(supportsSecurity:))
            .unwrap();
        class!(CLLocationManager)
            .verify_sel::<(), i32>(sel!(authorizationStatus))
            .unwrap();
        class!(CLLocationManager)
            .verify_sel::<(), ()>(sel!(requestWhenInUseAuthorization))
            .unwrap();
    }

    #[test]
    fn disconnect_requires_a_visible_unchanged_connection() {
        assert!(matches_current(Access::Granted, "test", || Some(
            "test".into()
        )));
        assert!(!matches_current(Access::Granted, "test", || Some(
            "TEST".into()
        )));
        assert!(!matches_current(Access::Granted, "test", || None));
        assert!(!matches_current(Access::Blocked, "test", || unreachable!()));
        assert!(!matches_current(Access::Ask, "", || unreachable!()));
    }

    #[test]
    fn display_controls_cannot_inject_lines_or_change_identity() {
        let entry = Entry {
            name: "ABC\n\u{202e}カフェ".into(),
            security: Security::Open,
            signal: -40,
            current: false,
        };
        assert_eq!(entry.label(), "ABC��カフェ");
        assert_ne!(entry.label(), entry.name);
    }

    #[test]
    fn current_first_then_strongest_radio_per_name_and_protection() {
        let entry = |name: &str, signal, security, current| Entry {
            name: name.into(),
            signal,
            security,
            current,
        };
        use Security::{Open, Protected, Unknown};
        let mut snapshot = Snapshot::state(State::Ready);
        snapshot.entries.push(entry("Studio", -80, Protected, true));
        snapshot.merge(vec![
            entry("Guest", -78, Open, false),
            entry("Studio", -40, Protected, false),
            entry("Guest", -50, Open, false),
            entry("Studio", -62, Open, false),
            entry("School", 0, Unknown, false),
        ]);
        assert_eq!(snapshot.entries.len(), 4);
        assert!(snapshot.entries[0].current);
        assert_eq!(snapshot.entries[1].name, "Guest");
        assert!(snapshot.entries[2].security == Open);
        assert_eq!(
            snapshot.entries.iter().map(Entry::bars).collect::<Vec<_>>(),
            [1, 3, 2, 0]
        );
    }
}
