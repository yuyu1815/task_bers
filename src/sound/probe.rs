//! Smorza / CaptureCheck.swift and CaptureCheckController.swift.
//! DeviceStart succeeding is not proof of consent. The only proof is a
//! non-zero sample from the unmuted, self-only tap of our own signal.
use super::{
    hal::{self, Device, Error, Hal, Mac},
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
const MAX_RETRY: Duration = Duration::from_secs(60);
const NO_OUTPUT: &str = "音声出力が見つかりません";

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
    fn start(hal: Rc<H>, device: &Device, diagnostic: bool) -> hal::Result<(Self, Duration)> {
        let (signal, signal_time) = Io::signal(hal.clone(), device, diagnostic)?;
        let (listener, listen_time) = Route::listen(hal, device, diagnostic)?;
        Ok((
            Self {
                listener,
                _signal: signal,
            },
            signal_time + listen_time,
        ))
    }
}

#[derive(Clone, Copy)]
enum State {
    Idle,
    NoOutput,
    Retry { at: Instant, reason: &'static str },
    Checking { restart: Instant, deadline: Instant },
    Blocked,
}

pub(super) struct Probe<H: Hal> {
    state: State,
    // A background check does not revoke the last proof while it runs.
    verified: Option<Verified>,
    check: Option<Check<H>>,
    device: Option<Device>,
    backoff: Duration,
    diagnostic: bool,
    samples: Option<Vec<f32>>,
}
impl<H: Hal> Probe<H> {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            verified: None,
            check: None,
            device: None,
            backoff: Duration::from_secs(1),
            diagnostic: false,
            samples: None,
        }
    }
    pub fn diagnostic() -> Self {
        Self {
            diagnostic: true,
            ..Self::new()
        }
    }
    pub fn diagnostic_result(self) -> Result<String, &'static str> {
        render::check_rms(
            self.samples
                .ok_or("システム音声の収録許可と出力先を確認してください")?,
        )
    }
    pub fn permission(&self) -> Permission {
        match self.state {
            State::Idle if self.verified.is_some() => Permission::Allowed,
            State::Idle | State::NoOutput | State::Retry { .. } => Permission::Unknown,
            State::Checking { .. } => Permission::Checking,
            State::Blocked => Permission::Blocked,
        }
    }
    pub fn problem(&self) -> Option<&'static str> {
        match self.state {
            State::NoOutput => Some(NO_OUTPUT),
            State::Retry { reason, .. } => Some(reason),
            _ => None,
        }
    }
    pub fn pending(&self) -> bool {
        matches!(
            self.state,
            State::NoOutput | State::Retry { .. } | State::Checking { .. }
        )
    }
    pub fn delay(&self, now: Instant) -> Option<Duration> {
        match self.state {
            State::NoOutput => Some(super::route::RETRY),
            State::Retry { at, .. } => Some(at.saturating_duration_since(now)),
            State::Checking { .. } => Some(POLL),
            _ => None,
        }
    }
    pub fn permit(&self) -> Option<Verified> {
        self.verified
    }
    pub fn request(&mut self, now: Instant) {
        if !self.pending() && self.verified.is_none() {
            self.begin(now);
        }
    }
    pub fn recheck(&mut self, now: Instant) {
        if self.permission() == Permission::Allowed {
            self.begin(now);
        }
    }
    pub fn cancel(&mut self) {
        *self = Self {
            verified: self.verified,
            ..Self::new()
        };
    }
    fn block(&mut self) {
        self.check = None;
        self.verified = None;
        self.state = State::Blocked;
    }
    fn begin(&mut self, now: Instant) {
        self.state = State::Checking {
            restart: now,
            deadline: now + TIMEOUT,
        };
    }
    pub fn poll(&mut self, hal: &Rc<H>, output: Option<&Device>) {
        // A default-device notification may arrive with the panel closed.
        // Retry once on a real switch, never on the check's own HAL events.
        let switched = self
            .device
            .as_ref()
            .zip(output)
            .is_none_or(|(old, new)| old.id != new.id || old.uid != new.uid);
        if !(self.pending() || switched && matches!(self.state, State::Blocked))
            || !hal.valid()
            || hal.closing()
        {
            return;
        }
        let now = hal.now();
        // No output is not a TCC denial. Defer the request without clearing
        // a previously verified preference, even over a long unplug/replug.
        let Some(device) = output else {
            self.check = None;
            self.device = None;
            self.state = State::NoOutput;
            return;
        };
        if self.device.as_ref() != Some(device) {
            self.device = Some(device.clone());
            self.check = None;
            if switched {
                self.backoff = Duration::from_secs(1);
            }
            if let State::Checking { restart, .. } = &mut self.state {
                // Discard samples from the wrong output, not the deadline.
                *restart = now;
            } else if switched {
                self.begin(now);
            }
        }
        if let State::Retry { at, .. } = self.state {
            if now < at {
                return;
            }
            self.begin(now);
        }
        let State::Checking {
            restart,
            mut deadline,
        } = self.state
        else {
            return;
        };
        if let Some(check) = &self.check {
            if check.listener.meters().take_peak() > 0. {
                if self.diagnostic {
                    hal.wait(POLL);
                    self.samples = self.check.take().and_then(|c| c.listener.finish_check());
                }
                self.check = None;
                self.state = State::Idle;
                self.verified = Some(Verified(()));
                self.backoff = Duration::from_secs(1);
                return;
            }
            if now >= deadline {
                self.block();
                return;
            }
        }
        if now < restart {
            return;
        }
        self.check = None;
        let started = Check::start(hal.clone(), device, self.diagnostic);
        let finished = hal.now();
        match started {
            Ok((check, prompt_time)) => {
                self.check = Some(check);
                if prompt_time >= Duration::from_secs(1) {
                    deadline = deadline.min(finished + ANSWER);
                }
                self.state = State::Checking {
                    restart: finished + RESTART,
                    deadline,
                };
            }
            Err(Error::Denied) => self.block(),
            Err(Error::Device(reason)) => {
                // Time spent without a working listener is no evidence of denial.
                self.state = State::Retry {
                    at: finished + self.backoff,
                    reason,
                };
                self.backoff = (self.backoff * 2).min(MAX_RETRY);
            }
        }
    }
}

/// Development-only command. No app settings, mute behavior or other processes
/// are involved. Run via open on the signed bundle for the correct TCC identity.
pub fn check_mixer() -> Result<String, &'static str> {
    std::thread::Builder::new()
        .name("TenBar check-mixer".into())
        .spawn(|| {
            objc2::rc::autoreleasepool(|_| {
                if !hal::bundled() {
                    return Err("署名済みの TenBar.app を open で起動してください");
                }
                let (tx, _rx) = mpsc::sync_channel(1);
                let hal = Rc::new(Mac::new(tx, Arc::default()).map_err(Error::message)?);
                let mut probe = Probe::diagnostic();
                probe.request(hal.now());
                while hal.valid() && probe.permission() == Permission::Checking {
                    let device = hal.output().ok_or(NO_OUTPUT)?;
                    probe.poll(&hal, Some(&device));
                    if let Some(reason) = probe.problem() {
                        return Err(reason);
                    }
                    if probe.permission() == Permission::Checking {
                        hal.wait(POLL);
                    }
                }
                probe.diagnostic_result()
            })
        })
        .map_err(|_| hal::FAILED.message())?
        .join()
        .map_err(|_| hal::FAILED.message())?
}
