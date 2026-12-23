//! Main-thread sampling and OS actions for the setup page. The timer never
//! requests access, opens a URL, moves the Dock or registers a login item.
use super::{Bar, Fly, Hit, keys, mac, windows};
use crate::{
    dock::{Dock, Feedback, Pending},
    menu,
    update::location::{self, Problem},
};
use std::time::Instant;
use tenbar::setup::{Call, Facts, Mac, Open, Permission, Requests, Startup, Step, Watch};

pub(crate) struct State {
    started: Instant,
    pub(crate) startup: Startup,
    access_watch: Watch,
    capture_watch: Watch,
    pending: Option<Pending>,
    pub os: Mac,
    pub requests: Requests,
    pub input: bool,
    pub location: Option<Problem>,
    pub copies: bool,
    pub similar: Vec<&'static str>,
    pub dock: Dock,
    pub feedback: Feedback,
}

impl State {
    pub fn new(
        demo: bool,
        ax: bool,
        capture: bool,
        saved: &tenbar::model::Setup,
        store: &tenbar::storage::Store,
    ) -> Self {
        let os = if demo {
            Mac::Classic
        } else {
            let os = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
            Mac::version(os.majorVersion, os.minorVersion)
        };
        let mut access_watch = Watch::default();
        let mut capture_watch = Watch::default();
        access_watch.observe(ax);
        capture_watch.observe(capture);
        Self {
            started: Instant::now(),
            startup: Startup::new(
                saved,
                store.fresh,
                demo || store.unreadable,
                Facts {
                    ax,
                    capture,
                    ..Default::default()
                },
            ),
            access_watch,
            capture_watch,
            pending: None,
            os,
            requests: Requests::default(),
            input: !demo && keys::input_access(),
            location: None,
            copies: false,
            similar: vec![],
            dock: Dock::default(),
            feedback: Feedback::Idle,
        }
    }

    fn sample(&mut self, saved: &mut tenbar::model::Setup) {
        self.copies = mac::duplicate_install();
        self.similar = mac::similar_bars();
        if self.pending.is_none() {
            let dock = Dock::read();
            dock.observe(saved);
            if self.dock.side != dock.side {
                self.feedback = Feedback::Idle;
            }
            self.dock = dock;
        }
    }

    pub(super) fn idle_delay(&self, page_open: bool) -> f64 {
        if self.pending.is_some() {
            0.08
        } else if page_open {
            0.25
        } else if let Some(remaining) = self.startup.remaining(self.started.elapsed())
            && !remaining.is_zero()
        {
            remaining.as_secs_f64().clamp(0.04, 0.46)
        } else {
            0.46
        }
    }
}

const NO_SETTINGS: &str = "システム設定を開けませんでした。画面の手順に沿って開いてください。";

fn open_setting(url: &str) -> bool {
    mac::open_url(url) || mac::open_url(menu::SYSTEM_URL)
}

fn perform_permission(call: Call) -> bool {
    match call {
        Call::Request(Permission::Access) => windows::request_access(),
        Call::Request(Permission::Capture) => windows::request_screen(),
        Call::Request(Permission::Input) => keys::request_access(),
        Call::Settings(p) => {
            return open_setting(match p {
                Permission::Access => menu::ACCESS_URL,
                Permission::Capture => menu::CAPTURE_URL,
                Permission::Input => menu::INPUT_URL,
            });
        }
    }
    true
}

impl Hit {
    pub(crate) fn permission(&self) -> Option<Permission> {
        match self {
            Hit::Access => Some(Permission::Access),
            Hit::Capture | Hit::PreviewSetup(_) => Some(Permission::Capture),
            Hit::Input => Some(Permission::Input),
            _ => None,
        }
    }
}

impl Bar {
    pub(crate) fn setup_facts(&self) -> Facts {
        Facts {
            ax: self.ax,
            capture: self.capture,
            overlap: self.setup.dock.side.destination(self.config.edge).is_some(),
            login: self.login == 1,
            location: self.setup.location.is_some(),
            copies: self.setup.copies,
            win_key: self.config.win_key,
            have_keys: self.have_keys,
        }
    }

    pub(crate) fn prepare_setup(&mut self) {
        self.setup.startup = Startup::default();
        if !self.demo {
            self.login = mac::login_status();
            self.setup.location = location::inspect()
                .err()
                .filter(|reason| matches!(reason, Problem::Translocated | Problem::ReadOnly));
            self.setup.sample(&mut self.config.setup);
        }
    }

    pub(crate) fn granted(&self, permission: Permission) -> bool {
        match permission {
            Permission::Access => self.ax,
            Permission::Capture => self.capture,
            Permission::Input => self.have_keys || self.setup.input,
        }
    }

    pub(crate) fn dock_settings(&mut self) {
        if !self.demo && !open_setting(menu::DOCK_URL) {
            self.message(NO_SETTINGS);
        }
    }

    pub(crate) fn permission_button(&mut self, permission: Permission) {
        let granted = self.granted(permission);
        if !self
            .setup
            .requests
            .press(self.setup.os, permission, granted, Instant::now(), |call| {
                self.demo || perform_permission(call)
            })
        {
            self.message(NO_SETTINGS);
        }
    }

    pub(super) fn permission_link(&mut self, hit: Hit) {
        self.dismiss();
        if let Some(p) = hit.permission() {
            if self.granted(p) {
                self.permission_button(p);
            } else {
                self.show_setup(Open::Manual(Some(Step::Permission(p))));
            }
        }
    }

    pub(crate) fn change_dock(&mut self, undo: bool) {
        if self.demo || self.setup.pending.is_some() {
            return;
        }
        self.setup.pending =
            Pending::begin(&mut self.config, &mut self.store, self.setup.dock, undo);
        self.setup.feedback = if self.setup.pending.is_some() {
            Feedback::Moving
        } else {
            Feedback::Failed
        };
        self.setup.dock = Dock::read();
    }

    pub(super) fn poll_setup(&mut self, now: Instant) {
        if self.demo || self.updates.suspended {
            return;
        }
        if let Some(change) = &self.setup.pending {
            self.setup.dock = Dock::read();
            let before = self.config.setup.clone();
            self.setup.feedback = change.verify(self.setup.dock, now, &mut self.config.setup);
            if self.setup.feedback != Feedback::Moving {
                self.setup.pending = None;
                if before != self.config.setup {
                    self.persist();
                } else {
                    self.refresh_preferences();
                }
            }
        }
        if self.fly != Fly::None
            || self.down.is_some()
            || objc2_app_kit::NSEvent::pressedMouseButtons() != 0
        {
            return;
        }
        if self.setup.access_watch.take_notice() {
            self.message("アクセシビリティの許可が外れました。窓の操作を止めています。");
            return;
        }
        if self.setup.capture_watch.take_notice() {
            self.message("画面収録の許可が外れました。プレビューはアイコンで表示します。");
            return;
        }
        if !self.preferences_open()
            && self
                .setup
                .startup
                .due(now.saturating_duration_since(self.setup.started))
        {
            self.setup.dock = Dock::read();
            let facts = self.setup_facts();
            if let Some(mode) = self.setup.startup.take(facts, &mut self.config.setup) {
                self.show_setup(mode);
            } else {
                facts.remember_grants(&mut self.config.setup);
                self.persist();
            }
        }
    }

    // Both a timer sample and a menu-bar action can be the first to
    // discover revocation. In either case discard all cached AX handles.
    pub(crate) fn observe_access(&mut self, trusted: bool) {
        if self.ax && !trusted {
            // No more AX calls, even for a previously adjusted window.
            self.work_area = Default::default();
            self.extra_links = Default::default();
            for e in &mut self.config.tray {
                if let tenbar::tray::Source::Extra { binding, .. } = &mut e.source {
                    *binding = 0;
                }
            }
        }
        self.ax = trusted;
        self.setup.access_watch.observe(trusted);
    }

    pub(super) fn refresh_permissions(&mut self) {
        if self.demo {
            return;
        }
        let before = self.setup_facts();
        let old = (self.setup.input, self.login);
        self.observe_access(windows::trusted());
        let capture = windows::screen_access();
        if self.capture && !capture && matches!(self.fly, Fly::Preview | Fly::View) {
            self.dismiss();
        }
        self.capture = capture;
        self.have_keys = keys::refresh(self.config.win_key);
        self.setup.input = keys::input_access();
        if self.fly == Fly::Actions || self.preferences_open() {
            self.login = mac::login_status();
        }
        self.setup.capture_watch.observe(self.capture);
        if self.capture {
            self.setup.requests.confirmed(Permission::Capture);
        }
        if self.have_keys {
            self.setup.requests.confirmed(Permission::Input);
        }
        let setup_open = self.setup_open();
        let saved = self.config.setup.clone();
        if setup_open {
            self.setup.sample(&mut self.config.setup);
        }
        if !self.store.unreadable && (saved.seen >= tenbar::setup::VERSION || saved.open) {
            self.config.setup.had_accessibility |= self.ax;
            self.config.setup.had_capture |= self.capture;
            if setup_open {
                self.setup_facts().remember_grants(&mut self.config.setup);
            }
        }
        if setup_open {
            self.update_setup(before);
        } else if before != self.setup_facts() || old != (self.setup.input, self.login) {
            self.refresh_preferences();
        }
        if saved != self.config.setup {
            self.persist();
        }
    }
}
