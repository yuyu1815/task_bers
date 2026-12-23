//! First-run decisions. No AppKit, permission requests, file or Dock access here.
use crate::model::{Edge, Setup, WinKey};
use std::time::{Duration, Instant};

pub const VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Access,
    Capture,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Location,
    Copies,
    Permission(Permission),
    Dock,
    Login,
}
pub const ACCESS: Step = Step::Permission(Permission::Access);
pub const CAPTURE: Step = Step::Permission(Permission::Capture);
pub const INPUT: Step = Step::Permission(Permission::Input);
pub const STEPS: [Step; 7] = [
    Step::Location,
    Step::Copies,
    ACCESS,
    CAPTURE,
    Step::Dock,
    Step::Login,
    INPUT,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub location: bool,
    pub copies: bool,
    pub ax: bool,
    pub capture: bool,
    pub overlap: bool,
    pub login: bool,
    pub have_keys: bool,
    pub win_key: WinKey,
}
impl Facts {
    pub fn recommended_missing(self) -> bool {
        !self.ax || !self.capture || self.overlap
    }
    pub fn needs_input(self, saved: &Setup) -> bool {
        self.win_key != WinKey::Off && !self.have_keys && (self.ax || saved.skipped_accessibility)
    }
    pub fn remember_grants(self, saved: &mut Setup) {
        if self.ax {
            saved.had_accessibility = true;
            saved.skipped_accessibility = false;
        }
        if self.capture {
            saved.had_capture = true;
            saved.skipped_capture = false;
        }
        if !self.overlap {
            saved.skipped_dock = false;
        }
    }
    pub fn close(self, saved: &mut Setup) {
        saved.open = false;
        saved.skipped_accessibility = !self.ax;
        saved.skipped_capture = !self.capture;
        saved.skipped_dock = self.overlap;
    }
}

#[derive(Default)]
pub struct Checklist {
    pub selected: Option<Step>,
    // Only an automatically opened page with no user input may be
    // interrupted by an automatic update.
    pub unattended: bool,
    deferred: Vec<Step>,
}
impl Checklist {
    pub fn begin(facts: Facts, saved: &mut Setup, mode: Open) -> Self {
        saved.seen = saved.seen.max(VERSION);
        saved.open = true;
        if matches!(mode, Open::Manual(_)) {
            saved.skipped_accessibility = false;
            saved.skipped_capture = false;
            saved.skipped_dock = false;
        }
        // A revocation is acknowledged only when the page really opens.
        if !facts.ax && saved.had_accessibility {
            saved.had_accessibility = false;
            saved.skipped_accessibility = false;
        }
        if !facts.capture && saved.had_capture {
            saved.had_capture = false;
            saved.skipped_capture = false;
        }
        facts.remember_grants(saved);
        let mut list = Self {
            unattended: !matches!(mode, Open::Manual(_)),
            ..Self::default()
        };
        let requested = match mode {
            Open::Manual(step) => step,
            Open::Revoked(step) => Some(step),
            _ => None,
        };
        if facts.location {
            list.selected = Some(Step::Location);
        } else if let Some(step) = requested
            && (step != INPUT || facts.win_key != WinKey::Off && !facts.have_keys)
        {
            // An explicit link to Input Monitoring defers AX for this tour.
            if step == INPUT && !facts.ax {
                saved.skipped_accessibility = true;
            }
            list.selected = Some(step);
        } else {
            list.advance(facts, saved);
        }
        list
    }

    // Selecting a deferred heading explicitly resumes it. If macOS
    // relaunches the app mid-step, the old skip must no longer apply.
    pub fn select(&mut self, step: Step, saved: &mut Setup) {
        self.selected = Some(step);
        match step {
            ACCESS => saved.skipped_accessibility = false,
            CAPTURE => saved.skipped_capture = false,
            Step::Dock => saved.skipped_dock = false,
            _ => self.deferred.retain(|&s| s != step),
        }
    }
    pub fn skip(&mut self, facts: Facts, saved: &mut Setup) {
        match self.selected {
            Some(ACCESS) => saved.skipped_accessibility = !facts.ax,
            Some(CAPTURE) => saved.skipped_capture = !facts.capture,
            Some(Step::Dock) => saved.skipped_dock = facts.overlap,
            Some(step) if !self.deferred.contains(&step) => self.deferred.push(step),
            _ => {}
        }
        self.advance(facts, saved);
    }
    pub fn advance(&mut self, facts: Facts, saved: &Setup) {
        self.selected = STEPS.into_iter().find(|step| {
            !self.deferred.contains(step)
                && match *step {
                    Step::Location => facts.location,
                    Step::Copies => facts.copies,
                    ACCESS => !facts.ax && !saved.skipped_accessibility,
                    CAPTURE => !facts.capture && !saved.skipped_capture,
                    Step::Dock => facts.overlap && !saved.skipped_dock,
                    Step::Login => !facts.login,
                    INPUT => facts.needs_input(saved),
                }
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Fresh,
    Upgrade,
    Resume,
    SetupRestart,
    Revoked(Step),
    Manual(Option<Step>),
}
impl Open {
    pub fn focus(self) -> bool {
        matches!(self, Self::Manual(_) | Self::Fresh | Self::SetupRestart)
    }
}

/// Take the launch snapshot once. A loss later in this process must never
/// cause a window to appear over the application the user is working in.
#[derive(Default)]
pub struct Startup(Option<Open>);
impl Startup {
    pub fn new(saved: &Setup, fresh: bool, unreadable: bool, facts: Facts) -> Self {
        Self(if unreadable {
            None
        } else if fresh {
            Some(Open::Fresh)
        } else if saved.had_accessibility && !facts.ax {
            Some(Open::Revoked(ACCESS))
        } else if saved.had_capture && !facts.capture {
            Some(Open::Revoked(CAPTURE))
        } else if saved.open {
            Some(Open::Resume)
        } else if saved.seen < VERSION {
            Some(Open::Upgrade)
        } else {
            None
        })
    }

    /// A replacement of a running instance is never a first launch, even
    /// when that instance hadn't written settings.json yet. Only the explicit
    /// setup button asks to resume with keyboard focus in the new process.
    pub fn relaunched(&mut self, from_setup: bool) {
        self.0 = match self.0 {
            Some(Open::Fresh) => Some(Open::Upgrade),
            Some(Open::Resume | Open::Revoked(_)) if from_setup => Some(Open::SetupRestart),
            other => other,
        };
    }

    pub fn remaining(&self, elapsed: Duration) -> Option<Duration> {
        let seconds = if self.0? == Open::Upgrade { 6 } else { 1 };
        Some(Duration::from_secs(seconds).saturating_sub(elapsed))
    }

    pub fn due(&self, elapsed: Duration) -> bool {
        self.remaining(elapsed) == Some(Duration::ZERO)
    }

    pub fn take(&mut self, facts: Facts, saved: &mut Setup) -> Option<Open> {
        let mode = self.0.take()?;
        if matches!(mode, Open::Revoked(_)) {
            if saved.had_accessibility && !facts.ax {
                return Some(Open::Revoked(ACCESS));
            }
            if saved.had_capture && !facts.capture {
                return Some(Open::Revoked(CAPTURE));
            }
            return saved.open.then_some(Open::Resume);
        }
        if mode == Open::Upgrade && !facts.recommended_missing() {
            saved.seen = VERSION;
            return None;
        }
        Some(mode)
    }
}

/// Two consecutive negative samples per loss, reset only after a grant.
#[derive(Clone, Copy, Default)]
pub struct Watch {
    granted: bool,
    suspect: bool,
    pending: bool,
}
impl Watch {
    pub fn observe(&mut self, allowed: bool) {
        let lost = self.granted && self.suspect && !allowed;
        self.granted = allowed || self.granted && !lost;
        self.suspect = self.granted && !allowed;
        // Cancel a queued notice if the grant returned while a flyout was open.
        self.pending = !allowed && (lost || self.pending);
    }
    pub fn take_notice(&mut self) -> bool {
        std::mem::take(&mut self.pending)
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mac {
    #[default]
    Classic,
    Early27,
    SelectedApps,
}
impl Mac {
    pub fn version(major: isize, minor: isize) -> Self {
        if (major, minor) >= (27, 3) {
            Self::SelectedApps
        } else if major == 27 {
            Self::Early27
        } else {
            Self::Classic
        }
    }
    pub fn access_name(self) -> &'static str {
        match self {
            Self::Classic => "アクセシビリティ",
            Self::Early27 => "アクセシビリティに関する許可",
            Self::SelectedApps => "システムとアプリの保護の上書き",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Request(Permission),
    Settings(Permission),
}
#[derive(Default)]
pub struct Requests {
    attempted: [bool; 3],
    opened: [Option<Instant>; 3],
}
impl Requests {
    pub fn settings(&self, os: Mac, permission: Permission) -> bool {
        os == Mac::SelectedApps || self.attempted[permission as usize]
    }
    pub fn press<T>(
        &mut self,
        os: Mac,
        permission: Permission,
        granted: bool,
        now: Instant,
        call: impl FnOnce(Call) -> T,
    ) -> T {
        if granted || self.settings(os, permission) {
            self.opened[permission as usize].get_or_insert(now);
            call(Call::Settings(permission))
        } else {
            self.attempted[permission as usize] = true;
            call(Call::Request(permission))
        }
    }
    // A system permission prompt can take the user to Settings directly,
    // without a second click in TenBar. Merely requesting access is not enough.
    pub fn observed_settings(&mut self, permission: Permission, now: Instant) {
        if self.attempted[permission as usize] {
            self.opened[permission as usize].get_or_insert(now);
        }
    }
    pub fn confirmed(&mut self, permission: Permission) {
        self.opened[permission as usize] = None;
    }
    pub fn suggest_restart(&self, permission: Permission, now: Instant) -> bool {
        permission != Permission::Access
            && self.opened[permission as usize].is_some_and(|opened| {
                now.saturating_duration_since(opened) >= Duration::from_secs(5)
            })
    }
}

pub fn screen_granted(preflight: bool, titles_visible: bool, denied: bool) -> bool {
    titles_visible || preflight && !denied
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Side {
    #[default]
    Bottom = 2,
    Left = 3,
    Right = 4,
}
impl Side {
    pub fn from_number(value: u8) -> Option<Self> {
        match value {
            2 => Some(Self::Bottom),
            3 => Some(Self::Left),
            4 => Some(Self::Right),
            _ => None,
        }
    }
    pub fn from_preference(value: Option<&str>) -> Self {
        match value {
            Some("left") => Self::Left,
            Some("right") => Self::Right,
            _ => Self::Bottom,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Bottom => "下",
            Self::Left => "左",
            Self::Right => "右",
        }
    }
    pub fn destination(self, edge: Edge) -> Option<Self> {
        match (self, edge) {
            (Self::Left, Edge::Left) => Some(Self::Right),
            (Self::Bottom, Edge::Bottom) | (Self::Right, Edge::Right) => Some(Self::Left),
            _ => None,
        }
    }
    pub fn restore(self, saved: &Setup) -> Option<Self> {
        let from = Self::from_number(saved.dock_before?)?;
        let to = Self::from_number(saved.dock_after?)?;
        if self == to && from != to {
            Some(from)
        } else if self == from && from != to {
            // A second move may still be pending. Keep the previous undo
            // available only at the location where it was valid.
            Self::from_number(saved.dock_previous?).filter(|&old| old != self)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Config;

    #[test]
    fn startup_delays_once_and_ignores_optional_steps() {
        let missing = Facts::default();
        let mut saved = Setup::default();
        let mut first = Startup::new(&saved, true, false, missing);
        assert!(!first.due(Duration::from_millis(999)));
        assert!(first.due(Duration::from_secs(1)));
        assert_eq!(first.take(missing, &mut saved), Some(Open::Fresh));
        assert!(Open::Fresh.focus());
        assert_eq!(first.take(missing, &mut saved), None);
        let mut old = Startup::new(&saved, false, false, missing);
        assert!(!old.due(Duration::from_secs(5)));
        assert!(old.due(Duration::from_secs(6)));
        assert_eq!(old.take(missing, &mut saved), Some(Open::Upgrade));
        assert!(!Open::Upgrade.focus());

        let ok = Facts {
            ax: true,
            capture: true,
            ..missing
        };
        let dock = Facts {
            overlap: true,
            ..ok
        };
        assert_eq!(
            Startup::new(&saved, false, false, dock).take(dock, &mut saved),
            Some(Open::Upgrade)
        );
        assert_eq!(
            Startup::new(&saved, false, false, ok).take(ok, &mut saved),
            None
        );
        assert_eq!(saved.seen, VERSION);
        assert!(!saved.open);
        assert_eq!(
            Startup::new(&saved, false, false, missing).take(missing, &mut saved),
            None
        );
        saved.open = true;
        assert_eq!(
            Startup::new(&saved, false, false, missing).take(missing, &mut saved),
            Some(Open::Resume)
        );
        assert_eq!(
            Startup::new(&saved, false, true, missing).take(missing, &mut saved),
            None
        );
    }

    #[test]
    fn only_a_fresh_launch_a_manual_open_and_the_setup_restart_take_keyboard_focus() {
        assert!(Open::Manual(None).focus());
        assert!(Open::Manual(Some(CAPTURE)).focus());
        assert!(Open::Fresh.focus());
        assert!(!Open::Upgrade.focus());
        assert!(!Open::Resume.focus());
        assert!(!Open::Revoked(ACCESS).focus());
        assert!(!Open::Revoked(CAPTURE).focus());
        let mut saved = Setup {
            open: true,
            ..Default::default()
        };
        let facts = Facts::default();
        for from_setup in [false, true] {
            let mut startup = Startup::new(&saved, false, false, facts);
            startup.relaunched(from_setup);
            assert_eq!(startup.take(facts, &mut saved).unwrap().focus(), from_setup);
            assert_eq!(startup.take(facts, &mut saved), None);
        }
        let mut next_login = Startup::new(&saved, false, false, facts);
        assert_eq!(next_login.take(facts, &mut saved), Some(Open::Resume));
    }

    #[test]
    fn loss_is_notified_once_and_acknowledged_on_the_next_launch() {
        let mut watch = Watch::default();
        let observations = [
            false, false, true, false, true, false, false, false, false, true, false, false,
        ];
        assert_eq!(
            observations.map(|v| {
                watch.observe(v);
                watch.take_notice()
            }),
            [
                false, false, false, false, false, false, true, false, false, false, false, true
            ]
        );
        for sample in [true, false, false, true] {
            watch.observe(sample);
        }
        assert!(!watch.take_notice());
        for step in [ACCESS, CAPTURE] {
            let facts = Facts::default();
            let mut saved = Setup {
                seen: VERSION,
                had_accessibility: step == ACCESS,
                had_capture: step == CAPTURE,
                skipped_accessibility: true,
                skipped_capture: true,
                ..Default::default()
            };
            let mode = Startup::new(&saved, false, false, facts)
                .take(facts, &mut saved)
                .unwrap();
            assert_eq!(mode, Open::Revoked(step));
            assert_eq!(
                Checklist::begin(facts, &mut saved, mode).selected,
                Some(step)
            );
            facts.close(&mut saved);
            assert!(!saved.had_accessibility && !saved.had_capture);
            assert_eq!(
                Startup::new(&saved, false, false, facts).take(facts, &mut saved),
                None
            );
        }
    }

    #[test]
    fn only_one_step_at_a_time_and_manual_open_revisits_skips() {
        let mut saved = Setup::default();
        let mut facts = Facts {
            location: true,
            copies: true,
            overlap: true,
            ..Default::default()
        };
        let mut list = Checklist::begin(facts, &mut saved, Open::Manual(Some(CAPTURE)));
        assert_eq!(list.selected, Some(Step::Location));
        facts.location = false;
        list.advance(facts, &saved);
        assert!(!facts.needs_input(&saved));
        for step in [
            Step::Copies,
            ACCESS,
            CAPTURE,
            Step::Dock,
            Step::Login,
            INPUT,
        ] {
            assert_eq!(list.selected, Some(step));
            list.skip(facts, &mut saved);
        }
        assert_eq!(list.selected, None);
        assert!(facts.needs_input(&saved));
        assert!(
            !Facts {
                have_keys: true,
                ..facts
            }
            .needs_input(&saved)
        );
        assert!(
            !Facts {
                win_key: WinKey::Off,
                ..facts
            }
            .needs_input(&saved)
        );
        facts.copies = false;
        assert_eq!(
            Checklist::begin(facts, &mut saved, Open::Resume).selected,
            Some(Step::Login)
        );
        facts.close(&mut saved);
        assert!(
            !saved.open
                && saved.skipped_accessibility
                && saved.skipped_capture
                && saved.skipped_dock
        );
        assert_eq!(
            Checklist::begin(facts, &mut saved, Open::Manual(None)).selected,
            Some(ACCESS)
        );
        assert!(!facts.needs_input(&saved));
        facts.ax = true;
        assert!(facts.needs_input(&saved));
    }

    #[test]
    fn reopening_a_skipped_step_survives_an_interrupted_tour() {
        let facts = Facts {
            overlap: true,
            ..Default::default()
        };
        let mut saved = Setup::default();
        let mut list = Checklist::begin(facts, &mut saved, Open::Fresh);
        list.skip(facts, &mut saved);
        list.skip(facts, &mut saved);
        assert!(saved.skipped_accessibility && saved.skipped_capture);
        list.select(CAPTURE, &mut saved);
        assert!(saved.open && saved.skipped_accessibility && !saved.skipped_capture);
        assert_eq!(
            Checklist::begin(facts, &mut saved, Open::Resume).selected,
            Some(CAPTURE)
        );
        let off = Facts {
            win_key: WinKey::Off,
            ..facts
        };
        assert_eq!(
            Checklist::begin(off, &mut saved, Open::Manual(Some(INPUT))).selected,
            Some(ACCESS)
        );
    }

    #[test]
    fn every_edge_and_guarded_undo() {
        use Side::*;
        for (edge, targets) in [
            (Edge::Bottom, [Some(Left), None, None]),
            (Edge::Left, [None, Some(Right), None]),
            (Edge::Top, [None, None, None]),
            (Edge::Right, [None, None, Some(Left)]),
        ] {
            assert_eq!([Bottom, Left, Right].map(|v| v.destination(edge)), targets);
        }
        assert_eq!(Side::from_preference(None), Bottom);
        assert_eq!(Side::from_preference(Some("left")), Left);
        assert_eq!(Side::from_preference(Some("right")), Right);
        let mut saved = Setup {
            dock_before: Some(2),
            dock_after: Some(3),
            ..Default::default()
        };
        assert_eq!(Left.restore(&saved), Some(Bottom));
        assert_eq!(Right.restore(&saved), None);
        for invalid in [None, Some(3), Some(0), Some(1), Some(255)] {
            saved.dock_before = invalid;
            assert_eq!(Left.restore(&saved), None);
        }
    }

    #[test]
    fn capture_evidence() {
        for bits in 0..8 {
            assert_eq!(
                screen_granted(bits & 4 != 0, bits & 2 != 0, bits & 1 != 0),
                [false, false, true, true, true, false, true, true][bits]
            );
        }
    }

    #[test]
    fn legacy_partial_and_round_trip() {
        let old: Config = serde_json::from_str(r#"{"edge":"Top"}"#).unwrap();
        assert_eq!(old.setup, Setup::default());
        let mut config: Config =
            serde_json::from_str(r#"{"setup":{"open":true,"dock_after":201,"future":true}}"#)
                .unwrap();
        assert_eq!(
            config.setup,
            Setup {
                open: true,
                dock_after: Some(201),
                ..Default::default()
            }
        );
        config.setup.seen = 1;
        config.setup.skipped_dock = true;
        let path = std::env::temp_dir().join(format!("tenbar-setup-{}.json", std::process::id()));
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn one_os_call_per_press_and_restart_waits_for_settings() {
        let now = Instant::now();
        for (major, minor, os) in [
            (14, 0, Mac::Classic),
            (26, 5, Mac::Classic),
            (27, 0, Mac::Early27),
            (27, 2, Mac::Early27),
            (27, 3, Mac::SelectedApps),
            (28, 0, Mac::SelectedApps),
        ] {
            assert_eq!(Mac::version(major, minor), os);
            let mut requests = Requests::default();
            for p in [Permission::Access, Permission::Capture, Permission::Input] {
                let mut calls = vec![];
                requests.press(os, p, false, now, |c| calls.push(c));
                let first = if os == Mac::SelectedApps {
                    Call::Settings(p)
                } else {
                    Call::Request(p)
                };
                assert_eq!(calls, [first]);
                requests.press(os, p, false, now, |c| calls.push(c));
                assert_eq!(calls, [first, Call::Settings(p)]);
                assert!(!requests.suggest_restart(p, now + Duration::from_millis(4999)));
                assert_eq!(
                    requests.suggest_restart(p, now + Duration::from_secs(5)),
                    p != Permission::Access
                );
            }
        }
    }

    #[test]
    fn opening_settings_from_a_system_prompt_also_starts_the_wait() {
        let now = Instant::now();
        let mut requests = Requests::default();
        let capture = Permission::Capture;
        let later = now + Duration::from_secs(10);
        requests.observed_settings(capture, now);
        assert!(!requests.suggest_restart(capture, later));
        requests.press(Mac::Classic, capture, false, now, |call| {
            assert_eq!(call, Call::Request(capture))
        });
        assert!(!requests.suggest_restart(capture, later));
        requests.observed_settings(capture, now);
        assert!(requests.suggest_restart(capture, later));
        requests.confirmed(capture);
        assert!(!requests.suggest_restart(capture, later));
        for p in [Permission::Access, Permission::Capture, Permission::Input] {
            Requests::default().press(Mac::Classic, p, true, now, |call| {
                assert_eq!(call, Call::Settings(p))
            });
        }
    }
}
