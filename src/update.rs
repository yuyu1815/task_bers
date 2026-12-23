//! The existing AppKit timer polls one job at a time. No catch-up timers,
//! HTTP callbacks, Security objects or archive work on the main thread.
mod archive;
mod handoff;
mod install;
pub(crate) mod location;
mod network;
mod policy;
mod signature;

use handoff::Receipt;
pub use handoff::instance;
use install::{Installed, Outcome, Package};
pub use policy::{Activity, CURRENT, RELEASES, Version};
use policy::{STARTUP, next_check};
use std::{
    collections::BTreeMap,
    fs::File,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, &'static str>;
const WORKER: &str = "更新処理を開始できませんでした";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Idle,
    Current,
    Checking,
    Downloading(Version),
    Ready(Version),
    Preparing,
    Failed(&'static str),
    Disabled(&'static str),
}
impl Status {
    pub fn label(self) -> String {
        match self {
            Self::Idle => "まだ確認していません".into(),
            Self::Current => "最新の版です".into(),
            Self::Checking => "確認中…".into(),
            Self::Downloading(v) => format!("ダウンロード中…　v{v}"),
            Self::Ready(v) => format!("準備完了　v{v}"),
            Self::Preparing => "旧版を退避し、署名を再確認しています…".into(),
            Self::Failed(reason) => format!("更新に失敗しました。{reason}"),
            Self::Disabled(reason) => format!("自動更新は利用できません。{reason}"),
        }
    }
}

enum Job {
    Probe,
    Check(Option<Arc<Package>>),
    Install(Arc<Package>),
}
enum Done {
    Eligible,
    Current,
    Ready(Arc<Package>),
    Deferred,
    Disabled(&'static str),
    Launched,
}
enum Progress {
    Download(Version),
    Confirm(Sender<bool>),
    Finished(Result<Done>),
}

fn work(job: Job, lock: &File, tx: &Sender<Progress>, cancel: &AtomicBool) -> Result<Done> {
    let installed = match Installed::current() {
        Ok(installed) => installed,
        Err(reason) => return Ok(Done::Disabled(reason)),
    };
    match job {
        Job::Probe => Ok(Done::Eligible),
        Job::Check(cached) => {
            let version = network::latest(cancel)?;
            if !installed.eligible(version)? {
                return Ok(Done::Current);
            }
            if let Some(package) = cached.filter(|p| p.version == version) {
                return Ok(Done::Ready(package));
            }
            tx.send(Progress::Download(version)).map_err(|_| WORKER)?;
            let zip = network::download(version, cancel)?;
            let package = Package { version, zip };
            installed.validate(&package)?;
            Ok(Done::Ready(Arc::new(package)))
        }
        Job::Install(package) => {
            let outcome = installed.install(&package, lock, || {
                let (reply, receive) = mpsc::channel();
                tx.send(Progress::Confirm(reply)).is_ok() && receive.recv().unwrap_or(false)
            })?;
            match outcome {
                Outcome::Deferred => Ok(Done::Deferred),
                Outcome::Launched => Ok(Done::Launched),
            }
        }
    }
}

struct Worker {
    automatic: bool,
    installing: Option<Version>,
    messages: Receiver<Progress>,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct ApplyFailures {
    automatic: u32,
    retry_after: Duration,
}
impl ApplyFailures {
    fn paused(&self) -> bool {
        self.automatic >= 3
    }
    fn record(&mut self, automatic: bool, at: Duration) {
        if automatic {
            self.automatic += 1;
        }
        self.retry_after = next_check(at, self.automatic.max(1));
    }
}

pub enum Action {
    None,
    Refresh,
    Notice(String),
    Suspend(Sender<bool>),
    Resume,
    Quit,
}

pub struct Updates {
    pub status: Status,
    pub suspended: bool,
    lock: Option<Arc<File>>,
    receipt: Option<Receipt>,
    notice: Option<String>,
    worker: Option<Worker>,
    ready: Option<Arc<Package>>,
    ready_since: Duration,
    last_touch: Instant,
    due: Duration,
    check_failures: u32,
    apply_failures: BTreeMap<Version, ApplyFailures>,
}
fn now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            status: Status::Idle,
            suspended: false,
            lock: None,
            receipt: None,
            notice: None,
            worker: None,
            ready: None,
            ready_since: Duration::ZERO,
            last_touch: Instant::now(),
            due: now() + STARTUP,
            check_failures: 0,
            apply_failures: BTreeMap::new(),
        }
    }
}

impl Updates {
    pub fn start(&mut self, lock: File, receipt: Option<Receipt>) {
        self.lock = Some(Arc::new(lock));
        self.receipt = receipt;
        self.spawn(Job::Probe, false);
    }
    pub fn touch(&mut self) {
        self.last_touch = Instant::now();
    }
    pub fn automatic(&mut self, enabled: bool) {
        if !enabled && let Some(worker) = self.worker.as_ref().filter(|w| w.automatic) {
            worker.cancelled.store(true, Ordering::Release);
        }
        if enabled {
            self.due = now() + STARTUP;
        }
    }
    pub fn can_check(&self) -> bool {
        self.worker.is_none()
            && (self.automatic_paused()
                || matches!(
                    self.status,
                    Status::Idle | Status::Current | Status::Failed(_)
                ))
    }
    pub fn ready_version(&self) -> Option<Version> {
        match self.status {
            Status::Ready(version) => Some(version),
            Status::Failed(_) => self.ready.as_ref().map(|p| p.version),
            _ => None,
        }
    }
    pub fn automatic_paused(&self) -> bool {
        self.ready_version()
            .and_then(|v| self.apply_failures.get(&v))
            .is_some_and(ApplyFailures::paused)
    }
    pub fn check(&mut self) {
        if self.can_check() {
            self.spawn(Job::Check(self.ready.clone()), false);
        }
    }
    fn package_for_apply(&self, automatic: bool, at: Duration) -> Option<Arc<Package>> {
        let package = self.ready.as_ref()?;
        if self.worker.is_some()
            || automatic
                && self
                    .apply_failures
                    .get(&package.version)
                    .is_some_and(|f| f.paused() || at < f.retry_after)
        {
            return None;
        }
        Some(package.clone())
    }
    pub fn apply(&mut self, automatic: bool) -> bool {
        let Some(package) = self.package_for_apply(automatic, now()) else {
            return false;
        };
        self.spawn(Job::Install(package), automatic);
        true
    }
    fn spawn(&mut self, job: Job, automatic: bool) {
        let Some(lock) = self.lock.clone() else {
            return;
        }; // offline guide
        let (tx, messages) = mpsc::channel();
        let (status, installing) = match &job {
            Job::Probe => (Status::Idle, None),
            Job::Check(_) => (Status::Checking, None),
            Job::Install(package) => (Status::Preparing, Some(package.version)),
        };
        self.status = status;
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let worker = std::thread::Builder::new()
            .name("TenBar update".into())
            .spawn(move || {
                let result = objc2::rc::autoreleasepool(|_| work(job, &lock, &tx, &cancel));
                let _ = tx.send(Progress::Finished(result));
            });
        self.worker = Some(Worker {
            automatic,
            installing,
            messages,
            cancelled,
        });
        if worker.is_err() {
            self.finish(Err(WORKER));
        }
    }
    fn finish(&mut self, result: Result<Done>) -> Action {
        let worker = self.worker.take();
        let resume = std::mem::take(&mut self.suspended);
        match result {
            Ok(Done::Launched) => return Action::Quit,
            Ok(Done::Eligible) => (),
            Ok(Done::Disabled(reason)) => {
                self.ready = None;
                self.status = Status::Disabled(reason);
            }
            Ok(Done::Deferred) => {
                if let Some(package) = &self.ready {
                    self.status = Status::Ready(package.version);
                }
            }
            Ok(done) => {
                self.check_failures = 0;
                self.due = next_check(now(), 0);
                if let Done::Ready(package) = done {
                    // Revalidating a cached version or deferring its installation
                    // must not restart the wait for quiet audio.
                    if self
                        .ready
                        .as_ref()
                        .is_none_or(|old| old.version != package.version)
                    {
                        self.ready_since = now();
                    }
                    self.status = Status::Ready(package.version);
                    self.ready = Some(package);
                } else {
                    self.ready = None;
                    self.status = Status::Current;
                }
            }
            Err(reason) => {
                self.status = Status::Failed(reason);
                if matches!(reason, install::BLOCKED | install::RESTORED) {
                    // A failed launch already has a persistent block on disk.
                    self.ready = None;
                    self.due = next_check(now(), 0);
                } else if let Some(worker) = worker
                    && let Some(version) = worker.installing
                {
                    // Keep the validated ZIP for manual use and retry in place.
                    // Each install still unpacks and verifies it from scratch.
                    self.apply_failures
                        .entry(version)
                        .or_default()
                        .record(worker.automatic, now());
                } else {
                    self.check_failures = self.check_failures.saturating_add(1);
                    self.due = next_check(now(), self.check_failures);
                }
            }
        }
        if resume {
            Action::Resume
        } else {
            Action::Refresh
        }
    }

    pub fn poll(&mut self, automatic: bool, saved: bool, activity: Activity) -> Action {
        if activity.busy() {
            self.touch();
        }
        let ready_for = self
            .ready
            .as_ref()
            .map_or(Duration::ZERO, |_| now().saturating_sub(self.ready_since));
        let idle = activity.can_install(self.last_touch.elapsed(), ready_for);
        // Acknowledge only after Bar::run and the first AppKit timer callback.
        if let Some(receipt) = self.receipt.take() {
            let restored = receipt.restored;
            if receipt.ready() {
                self.notice = Some(if restored {
                    self.status = Status::Failed(install::RESTORED);
                    install::RESTORED.into()
                } else {
                    format!("TenBar を v{CURRENT} に更新しました")
                });
            }
        }
        if !activity.busy()
            && let Some(note) = self.notice.take()
        {
            return Action::Notice(note);
        }
        let Some(worker) = self.worker.as_ref() else {
            if automatic && saved {
                if idle && self.ready.is_some() && self.apply(true) {
                    return Action::Refresh;
                }
                if self.can_check() && now() >= self.due {
                    self.spawn(Job::Check(self.ready.clone()), true);
                    return Action::Refresh;
                }
            }
            return Action::None;
        };
        let cancelled = worker.cancelled.load(Ordering::Acquire);
        match worker.messages.try_recv() {
            Err(TryRecvError::Empty) => Action::None,
            Err(TryRecvError::Disconnected) => self.finish(Err(WORKER)),
            Ok(Progress::Download(version)) => {
                self.ready = None;
                self.status = Status::Downloading(version);
                Action::Refresh
            }
            Ok(Progress::Confirm(reply)) => {
                // Check again after the worker has made and tested the backup.
                if !saved || cancelled || worker.automatic && (!automatic || !idle) {
                    let _ = reply.send(false);
                    Action::None
                } else {
                    self.suspended = true;
                    Action::Suspend(reply)
                }
            }
            Ok(Progress::Finished(_)) if cancelled => {
                self.worker = None;
                self.status = self
                    .ready
                    .as_ref()
                    .map_or(Status::Idle, |p| Status::Ready(p.version));
                Action::Refresh
            }
            Ok(Progress::Finished(result)) => self.finish(result),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(automatic: bool) -> (Updates, Sender<Progress>) {
        let (tx, messages) = mpsc::channel();
        let worker = Worker {
            automatic,
            installing: None,
            messages,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        (
            Updates {
                worker: Some(worker),
                due: Duration::ZERO,
                last_touch: Instant::now() - Duration::from_secs(240),
                ..Updates::default()
            },
            tx,
        )
    }

    fn package(version: Version) -> Arc<Package> {
        Arc::new(Package {
            version,
            zip: vec![1],
        })
    }

    fn fail_install(updates: &mut Updates, automatic: bool) {
        let (mut job, tx) = pending(automatic);
        let mut worker = job.worker.take().unwrap();
        worker.installing = updates.ready_version();
        assert!(worker.installing.is_some());
        updates.worker = Some(worker);
        updates.status = Status::Preparing;
        updates.suspended = true;
        tx.send(Progress::Finished(Err("swap failed"))).unwrap();
        assert!(matches!(
            updates.poll(true, true, Activity::default()),
            Action::Resume
        ));
    }

    #[test]
    fn successful_checks_do_not_reset_backoff_or_the_three_attempt_limit() {
        let mut updates = Updates::default();
        let v = Version([9, 8, 7]);
        let cached = package(v);
        updates.finish(Ok(Done::Ready(cached.clone())));
        for (failure, seconds) in [(1, 900), (2, 1800), (3, 3600)] {
            let before = now();
            fail_install(&mut updates, true);
            assert_eq!(updates.check_failures, 0);
            assert_eq!(updates.ready_version(), Some(v));
            let retry = &updates.apply_failures[&v];
            assert_eq!(retry.automatic, failure);
            let due = retry.retry_after;
            assert!((before..=now()).contains(&(due - Duration::from_secs(seconds))));
            assert!(
                updates
                    .package_for_apply(true, due - Duration::from_secs(1))
                    .is_none()
            );
            assert!(Arc::ptr_eq(
                &updates.package_for_apply(false, before).unwrap(),
                &cached
            ));
            // Even a failed network check followed by a successful recheck
            // cannot shorten the delay for this version.
            updates.finish(Err("network"));
            assert_eq!(updates.check_failures, 1);
            updates.finish(Ok(Done::Ready(cached.clone())));
            assert_eq!(updates.check_failures, 0);
            assert_eq!(updates.apply_failures[&v].retry_after, due);
            assert_eq!(updates.package_for_apply(true, due).is_some(), failure < 3);
        }
        updates.automatic(false);
        updates.automatic(true);
        assert!(updates.automatic_paused() && updates.can_check());
        assert!(updates.package_for_apply(true, Duration::MAX).is_none());
        assert!(updates.package_for_apply(false, now()).is_some());
        updates.finish(Ok(Done::Ready(package(Version([9, 8, 8])))));
        assert!(updates.package_for_apply(true, now()).is_some());
        updates.finish(Ok(Done::Ready(cached.clone())));
        assert!(updates.automatic_paused());
        let mut restarted = Updates::default();
        restarted.finish(Ok(Done::Ready(cached)));
        assert!(restarted.package_for_apply(true, now()).is_some());
    }

    #[test]
    fn manual_failures_and_deferrals_do_not_consume_automatic_attempts() {
        let mut updates = Updates::default();
        let version = Version([9, 8, 7]);
        updates.finish(Ok(Done::Ready(package(version))));
        fail_install(&mut updates, true);
        fail_install(&mut updates, false);
        updates.finish(Ok(Done::Deferred));
        fail_install(&mut updates, true);
        assert_eq!(updates.apply_failures[&version].automatic, 2);
        assert!(updates.package_for_apply(true, Duration::MAX).is_some());
        updates.finish(Err(install::BLOCKED));
        assert!(updates.package_for_apply(false, now()).is_none());
    }

    #[test]
    fn audio_wait_follows_the_ready_version_through_rechecks_and_final_confirmation() {
        let audio = Activity {
            audio_adjusted: true,
            ..Default::default()
        };
        let v = Version([9, 8, 7]);
        let (mut updates, _) = pending(true);
        updates.finish(Ok(Done::Ready(package(v))));
        assert!(matches!(updates.poll(true, true, audio), Action::None));
        updates.ready_since = now() - Duration::from_secs(86400);
        updates.finish(Ok(Done::Deferred));
        updates.finish(Ok(Done::Ready(package(v))));
        // No lock in this test, so apply signals a refresh but cannot start a worker.
        assert!(matches!(updates.poll(true, true, audio), Action::Refresh));
        let (mut job, tx) = pending(true);
        updates.worker = job.worker.take();
        let (answer, _receive) = mpsc::channel();
        tx.send(Progress::Confirm(answer)).unwrap();
        assert!(matches!(
            updates.poll(true, true, audio),
            Action::Suspend(_)
        ));
        updates.finish(Ok(Done::Ready(package(Version([9, 8, 8])))));
        assert!(matches!(updates.poll(true, true, audio), Action::None));
    }

    #[test]
    fn recheck_mixer_and_hidden_windows_after_backup_but_allow_manual_apply() {
        for activity in [
            Activity {
                audio_adjusted: true,
                ..Default::default()
            },
            Activity {
                showing_desktop: true,
                ..Default::default()
            },
        ] {
            for automatic in [true, false] {
                let (mut updates, tx) = pending(automatic);
                let (answer, receive) = mpsc::channel();
                tx.send(Progress::Confirm(answer)).unwrap();
                let action = updates.poll(true, true, activity);
                if automatic {
                    assert!(matches!(action, Action::None));
                    assert!(!receive.recv().unwrap());
                } else {
                    assert!(matches!(action, Action::Suspend(_)));
                }
                assert_eq!(updates.suspended, !automatic);
            }
        }
    }

    #[test]
    fn wake_events_do_not_duplicate_checks_or_catch_up_missed_days() {
        let (mut updates, tx) = pending(true);
        for _ in 0..5 {
            assert!(!updates.can_check());
            assert!(matches!(
                updates.poll(true, true, Activity::default()),
                Action::None
            ));
        }
        tx.send(Progress::Finished(Ok(Done::Current))).unwrap();
        assert!(matches!(
            updates.poll(true, true, Activity::default()),
            Action::Refresh
        ));
        assert_eq!(updates.status, Status::Current);
        assert!(updates.due > now() + Duration::from_secs(86000));
        for _ in 0..5 {
            assert!(matches!(
                updates.poll(true, true, Activity::default()),
                Action::None
            ));
        }
        updates.due = Duration::ZERO;
        assert!(matches!(
            updates.poll(false, true, Activity::default()),
            Action::None
        ));
        assert!(matches!(
            updates.poll(true, false, Activity::default()),
            Action::None
        ));
    }

    #[test]
    fn opt_out_cancels_only_automatic_work_and_never_auto_applies_manual_checks() {
        let version = Version([9, 9, 9]);
        for automatic in [true, false] {
            let (mut updates, tx) = pending(automatic);
            updates.automatic(false);
            assert_eq!(
                updates
                    .worker
                    .as_ref()
                    .unwrap()
                    .cancelled
                    .load(Ordering::Acquire),
                automatic
            );
            let package = Package {
                version,
                zip: vec![],
            };
            tx.send(Progress::Finished(Ok(Done::Ready(Arc::new(package)))))
                .unwrap();
            assert!(matches!(
                updates.poll(false, true, Activity::default()),
                Action::Refresh
            ));
            assert_eq!(
                updates.status,
                if automatic {
                    Status::Idle
                } else {
                    Status::Ready(version)
                }
            );
            assert!(matches!(
                updates.poll(false, true, Activity::default()),
                Action::None
            ));
            assert_eq!(updates.ready.is_some(), !automatic);
        }
    }

    #[test]
    fn confirm_again_after_backup_and_resume_on_error() {
        let (mut updates, tx) = pending(true);
        let (answer, receive) = mpsc::channel();
        let dragging = Activity {
            mouse_down: true,
            ..Default::default()
        };
        tx.send(Progress::Confirm(answer)).unwrap();
        assert!(matches!(updates.poll(true, true, dragging), Action::None));
        assert!(!receive.recv().unwrap());
        assert!(!updates.suspended);
        // An unrelated mouse down simply defers the switch. A settings
        // window opened in the meantime resets the quiet period.
        let settings = Activity {
            settings: true,
            ..Default::default()
        };
        assert!(updates.last_touch.elapsed().as_secs() >= 180);
        let (answer, receive) = mpsc::channel();
        tx.send(Progress::Confirm(answer)).unwrap();
        assert!(matches!(updates.poll(true, true, settings), Action::None));
        assert!(!receive.recv().unwrap());
        assert!(updates.last_touch.elapsed().as_secs() < 180);
        let (mut manual, tx) = pending(false);
        let (answer, _) = mpsc::channel();
        tx.send(Progress::Confirm(answer)).unwrap();
        assert!(matches!(
            manual.poll(false, true, settings),
            Action::Suspend(_)
        ));
        assert!(manual.suspended);
        tx.send(Progress::Finished(Err("failure"))).unwrap();
        assert!(matches!(manual.poll(false, true, settings), Action::Resume));
        assert!(!manual.suspended);
        assert_eq!(manual.status, Status::Failed("failure"));
    }
}
