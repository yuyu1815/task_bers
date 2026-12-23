//! Smorza / RouteManager.swift and MixerModel.swift. One HAL worker owns all
//! handles. The UI sends coalesced commands and reads ordinary Rust snapshots.
use super::{
    Level, Permission, Source,
    apps::{self, Group, Playback},
    hal::{self, Device, Hal, Mac},
    probe::{Probe, Verified},
    route::{ATTEMPTS, Pending, RETRY, Route},
};
use std::{
    collections::BTreeMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
use tenbar::model::{App, Config};

const REFRESH: Duration = Duration::from_millis(250);
const REMOVE: Duration = Duration::from_secs(2);
const IDLE: Duration = Duration::from_secs(5);
const STALLED: Duration = Duration::from_secs(2);
const SWITCH_LIMIT: Duration = Duration::from_secs(4);
const SILENCE: Duration = Duration::from_secs(10);
const MAX_SILENCE: Duration = Duration::from_secs(300);
const RECENT: Duration = Duration::from_secs(10);
const WAKE: Duration = Duration::from_secs(1);
const SHUTDOWN: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub(crate) struct Snapshot {
    pub rows: Vec<(Source, Option<&'static str>)>,
    pub permission: Permission,
    pub problem: Option<&'static str>,
    last_signal: Option<Instant>,
}
impl Snapshot {
    fn recent(&self, now: Instant) -> bool {
        self.last_signal
            .is_some_and(|at| now.saturating_duration_since(at) < RECENT)
    }
}

struct Silence {
    next: Instant,
    interval: Duration,
}

struct Slot<H: Hal> {
    route: Option<Route<H>>,
    pending: Option<Pending<H>>,
    output: Option<Device>,
    objects: Vec<u32>,
    failures: u8,
    problem: Option<&'static str>,
    retry: Option<Instant>,
    switch_by: Option<Instant>,
    idle: Option<Instant>,
    removal: Option<Instant>,
    progress: Instant,
    calls: u32,
    last_signal: Option<Instant>,
    silence: Option<Silence>,
}

impl<H: Hal> Slot<H> {
    fn new(group: &Group, device: &Device, now: Instant) -> Self {
        Self {
            route: None,
            pending: None,
            output: Some(device.clone()),
            objects: group.objects.clone(),
            failures: 0,
            problem: None,
            retry: None,
            switch_by: None,
            idle: None,
            removal: None,
            progress: now,
            calls: 0,
            last_signal: None,
            silence: None,
        }
    }

    fn clear_failures(&mut self) {
        self.failures = 0;
        self.problem = None;
        self.retry = None;
    }

    fn failed(&mut self, error: &'static str, now: Instant) {
        self.failures += 1;
        self.problem = Some(error);
        self.retry = (self.failures < ATTEMPTS).then_some(now + RETRY);
        if self.failures >= ATTEMPTS {
            self.route = None;
            self.switch_by = None;
        } else if self.switch_by.is_none()
            && let Some(route) = &mut self.route
        {
            // A pause or resume can race an unplug. Keep its mute under
            // the same limit as a detected device change.
            self.switch_by = Some(now + SWITCH_LIMIT);
            route.disconnect();
        }
    }

    fn expire(&mut self, now: Instant) -> bool {
        if self.switch_by.is_none_or(|end| now < end) {
            return false;
        }
        self.switch_by = None;
        self.pending = None;
        self.route = None;
        self.failures = ATTEMPTS;
        self.retry = None;
        self.problem = Some(if self.output.is_none() {
            "出力先なし・調節を解除"
        } else {
            "切替が時間切れ・調節を解除"
        });
        true
    }

    fn observe_output(&mut self, hal: &H, device: Option<&Device>, now: Instant) {
        if self.output.as_ref() != device {
            // The first tick after a long outage can also be the replug.
            // Expire the old mute before granting the new output a fresh try.
            if self.output.is_none() {
                self.expire(now);
            }
            self.pending = None;
            self.output = device.cloned();
            self.clear_failures();
            if self.route.as_ref().is_some_and(|route| {
                !route.detached()
                    && Some(&route.output) == device
                    && route.objects() == self.objects
            }) {
                self.switch_by = None;
            }
        }
        if let Some(route) = &mut self.route
            && Some(&route.output) != device
        {
            // A disappearing default, flapping IDs or a failed process-list
            // read must not restart the clock on a retained muting tap.
            self.switch_by.get_or_insert(now + SWITCH_LIMIT);
            if !route.detached() && (device.is_none() || !hal.connected(&route.output)) {
                route.disconnect();
            }
            if device.is_none() {
                self.problem = Some("出力先を待っています");
            }
        }
        self.expire(now);
    }

    fn silence_due(&mut self, playback: Playback, now: Instant) -> bool {
        if playback != Playback::Playing
            || self.switch_by.is_some()
            || !self.route.as_ref().is_some_and(Route::running)
        {
            self.silence = None;
            return false;
        }
        let silence = self.silence.get_or_insert(Silence {
            next: now + SILENCE,
            interval: SILENCE,
        });
        if now < silence.next {
            return false;
        }
        silence.interval = (silence.interval * 2).min(MAX_SILENCE);
        silence.next = now + silence.interval;
        true
    }

    // A return to 100 has a short grace period for a drag across the endpoint.
    fn release(&mut self, now: Instant, group: &Group, device: &Device) -> bool {
        let Some(route) = &self.route else {
            return false;
        };
        if self.switch_by.is_some()
            || route.output != *device
            || route.objects() != group.objects
            || (!route.running() && group.playback != Playback::Stopped)
        {
            return false;
        }
        route.meters().set(1.);
        self.last_signal = None;
        self.silence = None;
        now < *self.removal.get_or_insert(now + REMOVE)
    }

    fn sync(
        &mut self,
        hal: &Rc<H>,
        permit: Verified,
        group: &Group,
        device: &Device,
        level: Level,
        rebuild: bool,
    ) {
        let now = hal.now();
        self.removal = None;
        if self.objects != group.objects || rebuild {
            self.pending = None;
            self.clear_failures();
            self.objects.clone_from(&group.objects);
        }
        self.expire(now);
        if let Some(route) = &self.route
            && !route.detached()
        {
            route.meters().set(level.gain());
            if route.meters().take_peak() > 0. {
                self.last_signal = Some(now);
                self.silence = None;
            }
        }
        if self.failures >= ATTEMPTS || self.retry.is_some_and(|at| now < at) {
            return;
        }
        self.retry = None;

        let mut replace = rebuild || self.switch_by.is_some();
        if let Some(route) = &mut self.route {
            replace |= route.detached() || route.output != *device;
            if !replace && route.objects() != group.objects {
                replace = route.retarget(&group.objects).is_err();
            }
            let calls = route.meters().calls.load(Ordering::Relaxed);
            if group.playback == Playback::Stopped || !route.running() {
                self.progress = now;
            } else if calls != self.calls {
                // A buffer of zero samples is healthy progress, even when muted.
                self.progress = now;
                // Progress on the old device says nothing about a failed
                // replacement. It must not reset the retry budget.
                if !replace {
                    self.clear_failures();
                }
            } else if !replace && now.duration_since(self.progress) >= STALLED {
                self.failures += 1;
                if self.failures >= ATTEMPTS {
                    self.route = None;
                    self.problem = Some("音声経路が停止しました");
                    return;
                }
                replace = true;
            }
            self.calls = calls;
        }

        if replace || self.route.is_none() {
            // Keep a still-connected old path until the new path has started.
            if self.route.is_some() {
                self.switch_by.get_or_insert(now + SWITCH_LIMIT);
            }
            let result = Route::playback(
                hal.clone(),
                device,
                &group.objects,
                permit,
                level.gain(),
                &mut self.pending,
            );
            // A synchronous HAL call may have consumed the remaining time.
            // Release even a late success instead of extending the handoff.
            if self.expire(hal.now()) {
                return;
            }
            match result {
                Ok(None) => {
                    self.retry = Some(hal.now() + RETRY);
                    return;
                }
                Ok(Some(route)) => {
                    self.route = Some(route);
                    self.switch_by = None;
                    self.silence = None;
                    self.progress = hal.now();
                    self.calls = 0;
                    self.idle = None;
                    self.problem = None;
                }
                Err(e) => {
                    self.failed(e.message(), hal.now());
                    return;
                }
            }
        }
        let Some(route) = &mut self.route else {
            return;
        };
        if group.playback != Playback::Stopped {
            self.idle = None;
            if !route.running() {
                if let Err(e) = route.resume() {
                    self.failed(e.message(), hal.now());
                }
                self.calls = 0;
                self.progress = hal.now();
            }
        } else if route.running()
            && now >= *self.idle.get_or_insert(now + IDLE)
            && let Err(e) = route.pause()
        {
            self.failed(e.message(), hal.now());
        }
    }
}

#[derive(Default)]
struct Commands {
    visible: Option<bool>,
    running: Option<Vec<App>>,
    edits: BTreeMap<String, Level>,
    reset: bool,
    check: bool,
    wake: bool,
}

struct Manager<H: Hal> {
    hal: Rc<H>,
    probe: Probe<H>,
    slots: BTreeMap<String, Slot<H>>,
    activity: Option<H::Activity>,
    levels: BTreeMap<String, Level>,
    visible: bool,
    running: Vec<Source>,
    wake_at: Option<Instant>,
    retry_read: bool,
}

impl<H: Hal> Manager<H> {
    fn new(hal: Rc<H>, levels: BTreeMap<String, Level>, verified: bool) -> Self {
        let mut probe = Probe::new();
        if verified && !levels.is_empty() {
            probe.request(hal.now());
        }
        Self {
            hal,
            probe,
            slots: BTreeMap::new(),
            activity: None,
            levels,
            visible: false,
            running: vec![],
            wake_at: None,
            retry_read: false,
        }
    }

    fn apply(&mut self, commands: Commands) {
        let now = self.hal.now();
        if let Some(visible) = commands.visible {
            self.visible = visible;
        }
        if let Some(running) = commands.running {
            self.running = apps::running(&running);
        }
        if commands.wake {
            self.wake_at = Some(now + WAKE);
        }
        if commands.reset {
            self.slots.clear();
            self.activity = None;
            self.levels.clear();
            self.probe.cancel();
        }
        let edited = !commands.edits.is_empty();
        for (key, level) in commands.edits {
            if let Some(slot) = self.slots.get_mut(&key)
                && slot.pending.is_none()
                && slot.switch_by.is_none()
            {
                slot.clear_failures();
            }
            if level.adjusted() {
                self.levels.insert(key, level);
                self.probe.request(now);
            } else {
                self.levels.remove(&key);
            }
        }
        if edited && self.levels.is_empty() && self.probe.pending() {
            self.probe.cancel();
        }
        if commands.check {
            self.probe.request(now);
        }
    }

    fn poll_probe(&mut self, output: Option<&Device>, view: &mut Snapshot) {
        self.probe.poll(&self.hal, output);
        view.permission = self.probe.permission();
        view.problem = self.probe.problem();
        if self.probe.permit().is_none() {
            self.slots.clear();
            view.last_signal = None;
        }
    }

    fn tick(&mut self) -> Snapshot {
        let mut view = self.refresh();
        // A failed list read or the last app quitting can also end playback
        // during a background check. Don't leave its test signal running.
        if self.probe.pending()
            && self.probe.permit().is_some()
            && self.slots.values().all(|s| s.route.is_none())
        {
            if view.problem == self.probe.problem() {
                view.problem = None;
            }
            self.probe.cancel();
            view.permission = self.probe.permission();
        }
        // Parked IO and short handoffs still own muting taps. Keep the worker
        // responsive until the last playback tap goes away, including on errors.
        if self
            .slots
            .values()
            .any(|s| s.route.is_some() || s.pending.is_some())
        {
            self.activity
                .get_or_insert_with(|| self.hal.begin_activity());
        } else {
            self.activity = None;
        }
        view
    }

    fn refresh(&mut self) -> Snapshot {
        self.retry_read = false;
        let now = self.hal.now();
        let rebuild = self.wake_at.is_some_and(|deadline| now >= deadline);
        if rebuild {
            self.wake_at = None;
        }
        let mut view = Snapshot {
            permission: self.probe.permission(),
            ..Default::default()
        };
        let watch_output = self.probe.pending()
            || view.permission == Permission::Blocked
            || self.probe.permit().is_some() && !self.levels.is_empty();
        if !self.visible && self.slots.is_empty() && !watch_output {
            return view;
        }
        let output = self.hal.output();
        // Retire every vanished device's IO before starting any replacement.
        // Even with no current output the same short handoff deadline applies.
        for slot in self.slots.values_mut() {
            if !self.hal.valid() || self.hal.closing() {
                return view;
            }
            slot.observe_output(&self.hal, output.as_ref(), now);
        }
        if self.probe.permit().is_some()
            && self.probe.pending()
            && self.slots.values().any(|s| s.switch_by.is_some())
        {
            self.probe.cancel();
        }
        self.poll_probe(output.as_ref(), &mut view);
        if !self.hal.valid()
            || self.hal.closing()
            || (!self.visible && self.probe.permit().is_none())
        {
            return view;
        }
        // A transient read failure need not coincide with a property change.
        // Retry even when the panel is closed.
        let restoring = self.probe.permit().is_some() && !self.levels.is_empty();
        self.retry_read = restoring && output.is_none();
        if output.is_none() {
            self.slots.retain(|key, _| self.levels.contains_key(key));
            if !self.visible {
                return view;
            }
        }
        let Some(groups) = self.hal.groups() else {
            // Losing the list must not give an exhausted handoff a new
            // attempt, or a later read could immediately mute the app again.
            self.slots.retain(|key, slot| {
                self.levels.contains_key(key)
                    && (slot.switch_by.is_some() || slot.failures >= ATTEMPTS)
            });
            self.retry_read = restoring;
            view.problem = Some("アプリの一覧を取得できません");
            return view;
        };
        if let (Some(permit), Some(device)) = (self.probe.permit(), output.as_ref()) {
            let mut recheck = false;
            self.slots.retain(|key, slot| {
                groups.iter().any(|g| &g.source.key == key)
                    || slot.switch_by.is_some() && self.levels.contains_key(key)
            });
            for group in &groups {
                if !self.hal.valid() || self.hal.closing() {
                    break;
                }
                let key = &group.source.key;
                if let Some(&level) = self.levels.get(key) {
                    let slot = self
                        .slots
                        .entry(key.clone())
                        .or_insert_with(|| Slot::new(group, device, now));
                    slot.sync(&self.hal, permit, group, device, level, rebuild);
                    recheck |= slot.silence_due(group.playback, self.hal.now());
                    if slot.route.is_some() {
                        view.last_signal = view.last_signal.max(slot.last_signal);
                    }
                } else if let Some(slot) = self.slots.get_mut(key)
                    && !slot.release(now, group, device)
                {
                    self.slots.remove(key);
                }
            }
            // Coalesce silent apps into one self-only check. Do not delay a
            // device handoff for a probe or keep checking after the last app.
            if recheck
                && !self.probe.pending()
                && self.slots.values().all(|s| s.switch_by.is_none())
            {
                self.probe.recheck(self.hal.now());
                self.poll_probe(Some(device), &mut view);
            }
        }
        if self.visible {
            // Sliders and mute badges represent saved preferences. Explain
            // when a route has given up and the app is audible at full gain.
            if view.permission == Permission::Allowed
                && self.slots.values().any(|s| s.failures >= ATTEMPTS)
            {
                view.problem = Some(super::ORIGINAL_VOLUME);
            }
            for group in groups {
                let key = &group.source.key;
                let adjusted = self.levels.contains_key(key);
                if group.playback == Playback::Playing || adjusted {
                    let error = self
                        .slots
                        .get(key)
                        .and_then(|s| s.problem)
                        .or((output.is_none() && adjusted).then_some("出力先を選んでください"));
                    view.rows.push((group.source, error));
                }
            }
            for source in &self.running {
                if self.levels.contains_key(&source.key)
                    && !view.rows.iter().any(|(s, _)| s.key == source.key)
                {
                    let problem = self.slots.get(&source.key).and_then(|s| s.problem);
                    view.rows.push((source.clone(), problem));
                }
            }
            view.rows
                .sort_by(|(a, _), (b, _)| a.name.cmp(&b.name).then(a.key.cmp(&b.key)));
        }
        view
    }

    fn delay(&self) -> Option<Duration> {
        let mut delay = if self.visible || self.slots.values().any(|slot| slot.route.is_some()) {
            Some(REFRESH)
        } else if self.retry_read {
            Some(RETRY)
        } else {
            None
        };
        let now = self.hal.now();
        if let Some(wait) = self.probe.delay(now) {
            delay = Some(delay.map_or(wait, |d| d.min(wait)));
        }
        for deadline in self
            .wake_at
            .into_iter()
            .chain(self.slots.values().filter_map(|s| s.switch_by))
            .chain(self.slots.values().filter_map(|s| {
                // A retained route whose app is temporarily absent already
                // has a regular refresh. Don't spin on a missed retry.
                s.retry
                    .filter(|&at| s.route.is_none() || at > now)
                    .or(s.removal)
            }))
        {
            let wait = deadline.saturating_duration_since(now);
            delay = Some(delay.map_or(wait, |d| d.min(wait)));
        }
        delay
    }
}

#[derive(Default)]
struct Shared {
    commands: Mutex<Commands>,
    view: Mutex<Snapshot>,
    updated: AtomicBool,
    closing: Arc<AtomicBool>,
}
impl Shared {
    fn publish(&self, view: Snapshot) {
        *self.view.lock().unwrap() = view;
        self.updated.store(true, Ordering::Release);
    }
    fn checking(&self) {
        let mut view = self.view.lock().unwrap();
        if view.permission != Permission::Checking {
            view.permission = Permission::Checking;
            self.updated.store(true, Ordering::Release);
        }
    }
    fn take(&self) -> Commands {
        std::mem::take(&mut *self.commands.lock().unwrap())
    }
}

fn work(
    shared: Arc<Shared>,
    notify: SyncSender<()>,
    wake: Receiver<()>,
    mut levels: BTreeMap<String, Level>,
    mut verified: bool,
) {
    if !hal::supported() {
        shared.publish(Snapshot {
            problem: Some(hal::UNSUPPORTED),
            ..Default::default()
        });
        return;
    }
    let mut visible = false;
    let mut running = vec![];
    let mut previous = Permission::Unknown;
    while !shared.closing.load(Ordering::Acquire) {
        let mac = objc2::rc::autoreleasepool(|_| Mac::new(notify.clone(), shared.closing.clone()));
        let Ok(mac) = mac else {
            shared.publish(Snapshot {
                problem: Some("音声サービスの復帰を待っています"),
                ..Default::default()
            });
            let _ = wake.recv_timeout(Duration::from_secs(1));
            continue;
        };
        let mut state = Manager::new(Rc::new(mac), levels, verified);
        state.visible = visible;
        state.running = running;
        if matches!(previous, Permission::Checking | Permission::Allowed) {
            state.probe.request(state.hal.now());
        }
        while state.hal.valid() && !state.hal.closing() {
            let wait = objc2::rc::autoreleasepool(|_| {
                state.apply(shared.take());
                if state.probe.permission() == Permission::Checking {
                    // AudioDeviceStart may block here while macOS is asking.
                    shared.checking();
                    if !hal::bundled() {
                        state.probe = Probe::new();
                        shared.publish(Snapshot {
                            problem: Some("TenBar.app でお試しください"),
                            ..Default::default()
                        });
                        return None;
                    }
                }
                let view = state.tick();
                if state.hal.valid() {
                    shared.publish(view);
                }
                state.delay()
            });
            if !state.hal.valid() || state.hal.closing() {
                break;
            }
            if let Some(wait) = wait {
                let _ = wake.recv_timeout(wait);
            } else if wake.recv().is_err() {
                break;
            }
        }
        // On service reset the old HAL is invalid. Dropping its objects only
        // frees Rust storage. New listeners, identities and checks start afresh.
        previous = if state.probe.pending() {
            Permission::Checking
        } else {
            state.probe.permission()
        };
        verified = false;
        levels = state.levels;
        visible = state.visible;
        running = state.running;
        objc2::rc::autoreleasepool(|_| {
            drop(state.probe);
            drop(state.slots);
            drop(state.activity);
            drop(state.hal);
        });
    }
}

struct Worker {
    shared: Arc<Shared>,
    notify: SyncSender<()>,
    done: Receiver<()>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        let _ = self.notify.try_send(());
        // The OS permission dialog can hold AudioDeviceStart indefinitely.
        let _ = self.done.recv_timeout(SHUTDOWN);
    }
}

#[derive(Default)]
pub struct Mixer {
    worker: Option<Worker>,
    visible: bool,
    running: Vec<App>,
}

impl Mixer {
    pub fn start(&mut self, config: &Config) {
        if self.worker.is_some() {
            return;
        }
        let shared = Arc::new(Shared::default());
        let (notify, wake) = mpsc::sync_channel(1);
        let (finished, done) = mpsc::channel();
        let levels = config.app_volumes.clone();
        let verified = config.mixer_verified;
        let sender = notify.clone();
        let state = shared.clone();
        if std::thread::Builder::new()
            .name("TenBar mixer".into())
            .spawn(move || {
                work(state, sender, wake, levels, verified);
                let _ = finished.send(());
            })
            .is_ok()
        {
            self.worker = Some(Worker {
                shared,
                notify,
                done,
            });
        }
    }
    pub fn shutdown(&mut self) {
        *self = Self::default();
    }

    fn send(&self, command: impl FnOnce(&mut Commands)) {
        if let Some(worker) = &self.worker {
            // The mutex is never held while running any HAL call. One pending
            // wake-up covers every edit, retaining only the latest per key.
            command(&mut worker.shared.commands.lock().unwrap());
            let _ = worker.notify.try_send(());
        }
    }
    pub fn set(&self, key: &str, level: Level) {
        self.send(|c| {
            c.edits.insert(key.to_owned(), level);
        });
    }
    pub fn reset(&self) {
        self.send(|c| {
            c.reset = true;
            c.edits.clear();
            c.check = false;
        });
    }
    pub fn request_check(&self) {
        self.send(|c| c.check = true);
    }
    pub fn permission(&self) -> Permission {
        self.worker.as_ref().map_or(Permission::Unknown, |w| {
            w.shared.view.lock().unwrap().permission
        })
    }
    pub fn updated(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.shared.updated.swap(false, Ordering::AcqRel))
    }
    pub fn did_wake(&self) {
        self.send(|c| c.wake = true);
    }
    pub fn panel(&mut self, visible: bool, running: &[App]) {
        if self.visible == visible && (!visible || self.running == running) {
            return;
        }
        self.visible = visible;
        self.running = if visible { running.to_vec() } else { vec![] };
        self.send(|c| {
            c.visible = Some(visible);
            c.running = Some(self.running.clone());
        });
    }
    pub(crate) fn snapshot(&self) -> Snapshot {
        self.worker.as_ref().map_or_else(
            || Snapshot {
                problem: Some("音量ミキサーを開始できません"),
                ..Default::default()
            },
            |w| w.shared.view.lock().unwrap().clone(),
        )
    }
    pub fn recent_audio(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.shared.view.lock().unwrap().recent(Instant::now()))
    }
    #[cfg(debug_assertions)]
    pub fn candidate_count() -> Result<usize, &'static str> {
        if !hal::supported() {
            return Err(hal::UNSUPPORTED);
        }
        apps::Monitor::default()
            .read()
            .map(|groups| {
                groups
                    .iter()
                    .filter(|g| g.playback == Playback::Playing)
                    .count()
            })
            .ok_or(hal::FAILED.message())
    }
}

#[cfg(test)]
mod tests;
