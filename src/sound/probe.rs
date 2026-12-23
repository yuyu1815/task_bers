//! Smorza / CaptureCheck.swift and CaptureCheckController.swift.
//! DeviceStart succeeding is not proof of consent. The only proof is a
//! non-zero sample from the unmuted, self-only tap of our own signal.
use super::{
    hal::{self, Device, Hal, Mac, Result},
    render,
    route::{Io, Route},
};
use std::{
    rc::Rc,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

pub(super) const POLL: Duration = Duration::from_millis(100);
const RESTART: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(30);
const ANSWER: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    #[default]
    Unknown,
    Checking,
    Allowed,
    Blocked,
}

// Only this module can issue a permit for a muting tap.
#[derive(Clone, Copy)]
pub(super) struct Verified(());

struct Check<H: Hal> {
    // Drop listener, aggregate and tap before stopping the output signal.
    listener: Route<H>,
    _signal: Io<H>,
}
impl<H: Hal> Check<H> {
    fn start(hal: Rc<H>, device: &Device, diagnostic: bool) -> Result<Self> {
        let signal = Io::signal(hal.clone(), device, diagnostic)?;
        let listener = Route::listen(hal, device, diagnostic)?;
        Ok(Self {
            listener,
            _signal: signal,
        })
    }
}

pub(super) struct Probe<H: Hal> {
    state: Permission,
    check: Option<Check<H>>,
    waiting_for_output: bool,
    restart: Instant,
    deadline: Instant,
    diagnostic: bool,
    samples: Option<Vec<f32>>,
}
impl<H: Hal> Probe<H> {
    pub fn new(now: Instant) -> Self {
        Self {
            state: Permission::Unknown,
            check: None,
            waiting_for_output: false,
            restart: now,
            deadline: now,
            diagnostic: false,
            samples: None,
        }
    }
    pub fn permission(&self) -> Permission {
        self.state
    }
    pub fn pending(&self) -> bool {
        self.waiting_for_output || self.state == Permission::Checking
    }
    pub fn permit(&self) -> Option<Verified> {
        (self.state == Permission::Allowed).then_some(Verified(()))
    }
    pub fn request(&mut self, now: Instant) {
        if matches!(self.state, Permission::Unknown | Permission::Blocked) {
            self.state = Permission::Checking;
            self.waiting_for_output = false;
            self.restart = now;
            self.deadline = now + TIMEOUT;
        }
    }
    pub fn poll(&mut self, hal: &Rc<H>, output: Option<&Device>) {
        if !self.pending() || !hal.valid() || hal.closing() {
            return;
        }
        let now = hal.now();
        // No output is not a TCC denial. Defer the request without clearing
        // a previously verified preference, even over a long unplug/replug.
        let Some(device) = output else {
            self.check = None;
            self.waiting_for_output = true;
            self.state = Permission::Unknown;
            return;
        };
        if self.waiting_for_output {
            self.request(now);
            return;
        }
        if let Some(check) = &self.check {
            if check.listener.output != *device {
                self.check = None;
                self.restart = now;
            } else if check.listener.meters().take_peak() > 0. {
                if self.diagnostic {
                    hal.wait(POLL);
                    self.samples = self.check.take().and_then(|c| c.listener.finish_check());
                }
                self.check = None;
                self.state = Permission::Allowed;
                return;
            }
        }
        if now >= self.deadline {
            self.check = None;
            self.state = Permission::Blocked;
            return;
        }
        if now < self.restart {
            return;
        }
        self.check = None;
        self.check = Check::start(hal.clone(), device, self.diagnostic).ok();
        let finished = hal.now();
        self.restart = finished + RESTART;
        // Starting IO can wait inside macOS until the prompt is answered.
        if finished.duration_since(now) >= Duration::from_secs(1) {
            self.deadline = self.deadline.min(finished + ANSWER);
            if self.check.is_none() {
                self.state = Permission::Blocked;
            }
        }
    }
}

/// Development-only command. No app settings, mute behavior or other processes
/// are involved. Run via open on the signed bundle for the correct TCC identity.
pub fn check_mixer() -> Result<String> {
    std::thread::Builder::new()
        .name("TenBar check-mixer".into())
        .spawn(|| {
            objc2::rc::autoreleasepool(|_| {
                if !hal::bundled() {
                    return Err("署名済みの TenBar.app を open で起動してください");
                }
                let (tx, _rx) = mpsc::sync_channel(1);
                let hal = Rc::new(Mac::new(tx, Arc::default())?);
                let mut probe = Probe::new(hal.now());
                probe.diagnostic = true;
                probe.request(hal.now());
                while hal.valid() && probe.permission() == Permission::Checking {
                    let device = hal.output().ok_or("音声出力が見つかりません")?;
                    probe.poll(&hal, Some(&device));
                    if probe.permission() == Permission::Checking {
                        hal.wait(POLL);
                    }
                }
                render::check_rms(
                    probe
                        .samples
                        .ok_or("システム音声の収録許可と出力先を確認してください")?,
                )
            })
        })
        .map_err(|_| hal::FAILED)?
        .join()
        .map_err(|_| hal::FAILED)?
}
