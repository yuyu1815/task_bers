//! Smorza / RouteManager.swift and MixerModel.swift. One HAL worker owns all
//! handles. The UI sends coalesced commands and reads ordinary Rust snapshots.
use super::{
    Level, Permission, Source,
    apps::{self, Group, Playback},
    hal::{self, Device, Hal, Mac},
    probe::{self, Probe, Verified},
    route::{ATTEMPTS, RETRY, Route},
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

struct Slot<H: Hal> {
    route: Option<Route<H>>,
    output: Device,
    objects: Vec<u32>,
    failures: u8,
    problem: Option<&'static str>,
    retry: Instant,
    idle: Option<Instant>,
    removal: Option<Instant>,
    progress: Instant,
    calls: u32,
    last_signal: Option<Instant>,
}

impl<H: Hal> Slot<H> {
    fn new(group: &Group, device: &Device, now: Instant) -> Self {
        Self {
            route: None,
            output: device.clone(),
            objects: group.objects.clone(),
            failures: 0,
            problem: None,
            retry: now,
            idle: None,
            removal: None,
            progress: now,
            calls: 0,
            last_signal: None,
        }
    }

    fn clear_failures(&mut self, now: Instant) {
        self.failures = 0;
        self.problem = None;
        self.retry = now;
    }

    fn failed(&mut self, error: &'static str, now: Instant) {
        // No muting tap may survive a failed start, resume or replacement.
        self.route = None;
        self.failures += 1;
        self.problem = Some(error);
        self.retry = now + RETRY;
    }

    // A return to 100 has a short grace period for a drag across the endpoint.
    fn release(&mut self, now: Instant, group: &Group, device: &Device) -> bool {
        let Some(route) = &self.route else {
            return false;
        };
        if route.output != *device
            || route.objects() != group.objects
            || (!route.running() && group.playback != Playback::Stopped)
        {
            return false;
        }
        route.meters().set(1.);
        self.last_signal = None;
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
        if self.output != *device || self.objects != group.objects || rebuild {
            self.clear_failures(now);
            self.output = device.clone();
            self.objects.clone_from(&group.objects);
        }
        if self.failures >= ATTEMPTS || now < self.retry {
            return;
        }

        let mut replace = rebuild;
        if let Some(route) = &mut self.route {
            replace |= route.output != *device;
            if !replace && route.objects() != group.objects {
                replace = route.retarget(&group.objects).is_err();
            }
            let meters = route.meters();
            meters.set(level.gain());
            if meters.take_peak() > 0. {
                self.last_signal = Some(now);
            }
            let calls = meters.calls.load(Ordering::Relaxed);
            if group.playback == Playback::Stopped || !route.running() {
                self.progress = now;
            } else if calls != self.calls {
                // A buffer of zero samples is healthy progress, even when muted.
                self.progress = now;
                self.clear_failures(now);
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
            match Route::playback(hal.clone(), device, &group.objects, permit, level.gain()) {
                Ok(route) => {
                    self.route = Some(route);
                    self.progress = hal.now();
                    self.calls = 0;
                    self.idle = None;
                    self.problem = None;
                }
                Err(e) => {
                    self.failed(e, hal.now());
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
                    self.failed(e, hal.now());
                }
                self.calls = 0;
                self.progress = hal.now();
            }
        } else if route.running()
            && now >= *self.idle.get_or_insert(now + IDLE)
            && let Err(e) = route.pause()
        {
            self.failed(e, hal.now());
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
    levels: BTreeMap<String, Level>,
    visible: bool,
    running: Vec<Source>,
    wake_at: Option<Instant>,
    retry_read: bool,
}

impl<H: Hal> Manager<H> {
    fn new(hal: Rc<H>, levels: BTreeMap<String, Level>, verified: bool) -> Self {
        let mut probe = Probe::new(hal.now());
        if verified && !levels.is_empty() {
            probe.request(hal.now());
        }
        Self {
            hal,
            probe,
            slots: BTreeMap::new(),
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
            self.levels.clear();
            if self.probe.permission() != Permission::Allowed {
                self.probe = Probe::new(now);
            }
        }
        let edited = !commands.edits.is_empty();
        for (key, level) in commands.edits {
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.clear_failures(now);
            }
            if level.adjusted() {
                self.levels.insert(key, level);
                if self.probe.permission() == Permission::Unknown {
                    self.probe.request(now);
                }
            } else {
                self.levels.remove(&key);
            }
        }
        if edited && self.levels.is_empty() && self.probe.pending() {
            self.probe = Probe::new(now);
        }
        if commands.check {
            self.probe.request(now);
        }
    }

    fn tick(&mut self) -> Snapshot {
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
        if !self.visible
            && self.slots.is_empty()
            && !self.probe.pending()
            && (self.levels.is_empty() || self.probe.permit().is_none())
        {
            return view;
        }
        let output = self.hal.output();
        self.probe.poll(&self.hal, output.as_ref());
        view.permission = self.probe.permission();
        if !self.hal.valid()
            || self.hal.closing()
            || (!self.visible && self.probe.permit().is_none())
        {
            return view;
        }
        // A transient read failure need not coincide with a property change.
        // Fail open immediately, then retry even when the panel is closed.
        let restoring = self.probe.permit().is_some() && !self.levels.is_empty();
        self.retry_read = restoring && output.is_none();
        if let Some(device) = &output {
            // A new device can take time to publish its streams. Free every
            // disconnected path before waiting for the first replacement.
            for slot in self.slots.values_mut() {
                if !self.hal.valid() || self.hal.closing() {
                    return view;
                }
                if let Some(route) = &slot.route
                    && route.output != *device
                    && !self.hal.connected(&route.output)
                {
                    slot.route = None;
                }
            }
        } else {
            self.slots.clear();
            if !self.visible {
                return view;
            }
        }
        let Some(groups) = self.hal.groups() else {
            self.slots.clear();
            self.retry_read = restoring;
            view.problem = Some("アプリの一覧を取得できません");
            return view;
        };
        if let (Some(permit), Some(device)) = (self.probe.permit(), output.as_ref()) {
            self.slots
                .retain(|key, _| groups.iter().any(|g| &g.source.key == key));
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
                    if slot.route.is_some() {
                        view.last_signal = view.last_signal.max(slot.last_signal);
                    }
                } else if let Some(slot) = self.slots.get_mut(key)
                    && !slot.release(now, group, device)
                {
                    self.slots.remove(key);
                }
            }
        } else {
            self.slots.clear();
        }
        if self.visible {
            for group in groups {
                let key = &group.source.key;
                let adjusted = self.levels.contains_key(key);
                if group.playback == Playback::Playing || adjusted {
                    let error = if output.is_none() && adjusted {
                        Some("出力先を選んでください")
                    } else {
                        self.slots.get(key).and_then(|s| s.problem)
                    };
                    view.rows.push((group.source, error));
                }
            }
            for source in &self.running {
                if self.levels.contains_key(&source.key)
                    && !view.rows.iter().any(|(s, _)| s.key == source.key)
                {
                    view.rows.push((source.clone(), None));
                }
            }
            view.rows
                .sort_by(|(a, _), (b, _)| a.name.cmp(&b.name).then(a.key.cmp(&b.key)));
        }
        view
    }

    fn delay(&self) -> Option<Duration> {
        let mut delay = if self.probe.permission() == Permission::Checking {
            Some(probe::POLL)
        } else if self.visible || self.slots.values().any(|slot| slot.route.is_some()) {
            Some(REFRESH)
        } else if self.retry_read || self.probe.pending() {
            Some(RETRY)
        } else {
            None
        };
        let now = self.hal.now();
        for deadline in self
            .wake_at
            .into_iter()
            .chain(self.slots.values().filter_map(|s| {
                if s.failures > 0 && s.failures < ATTEMPTS && s.route.is_none() {
                    Some(s.retry)
                } else {
                    s.removal
                }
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
                        state.probe = Probe::new(state.hal.now());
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
    pub fn candidate_count() -> hal::Result<usize> {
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
            .ok_or(hal::FAILED)
    }
}

#[cfg(test)]
mod tests;
