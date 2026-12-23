//! Reversible adjustments. Quartz and AppKit geometry arrive from the bar.
//! One worker owns every AX handle, including those kept for restoration.
use super::{
    AXUIElementCreateApplication, AXUIElementSetAttributeValue, AXUIElementSetMessagingTimeout, Ax,
    CFArrayGetCount, CFArrayGetValueAtIndex, CFEqual, CFRetain, Overview, Ptr, trusted,
};
use crate::mac::{self, DisplayArea, ns};
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tenbar::{
    layout::{self, Rect, r},
    model::{Config, Edge},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Tiled,
    Maximized,
}
impl Kind {
    fn fit(self, window: Rect, area: DisplayArea, edge: Edge) -> Option<Rect> {
        if layout::covers_display(window, area.screen) {
            return None;
        }
        match self {
            Self::Tiled => layout::fit_tiled(window, area.visible, area.bar, edge),
            Self::Maximized => layout::fit_maximized(window, area.visible, area.bar, edge),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Modes {
    tiled: bool,
    maximized: bool,
}
impl Modes {
    fn new(c: &Config) -> Self {
        Self {
            tiled: c.fit_tiled && !c.auto_hide,
            maximized: c.fit_windows && !c.auto_hide,
        }
    }
    fn enabled(self, kind: Kind) -> bool {
        match kind {
            Kind::Tiled => self.tiled,
            Kind::Maximized => self.maximized,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Candidate {
    pid: i32,
    id: u32,
    frame: Rect,
    kind: Kind,
}
impl Candidate {
    // A second AX window at the same coordinates may be on another Space.
    // Check both directions within the owning process before writing.
    fn matching<'a, T>(self, group: &[Self], windows: &'a [(T, Rect)]) -> Option<&'a T> {
        let mut matching = windows
            .iter()
            .filter(|(_, frame)| layout::near(self.frame, *frame, 2.));
        let (target, frame) = matching.next()?;
        (matching.next().is_none()
            && group
                .iter()
                .filter(|other| layout::near(other.frame, *frame, 2.))
                .count()
                == 1)
            .then_some(target)
    }

    pub(super) fn new(
        c: &Config,
        area: DisplayArea,
        pid: i32,
        id: u32,
        frame: Rect,
        front: bool,
    ) -> Option<Self> {
        if id == 0 {
            return None;
        }
        let modes = Modes::new(c);
        let kind = if front && modes.maximized && Kind::Maximized.fit(frame, area, c.edge).is_some()
        {
            Kind::Maximized
        } else if modes.tiled && Kind::Tiled.fit(frame, area, c.edge).is_some() {
            Kind::Tiled
        } else {
            return None;
        };
        Some(Self {
            pid,
            id,
            frame,
            kind,
        })
    }
}

#[derive(Default)]
struct Samples {
    previous: Vec<Candidate>,
    completed: Option<Candidate>,
}
impl Samples {
    fn covered(&mut self, scan: &Overview) -> bool {
        // The existing opt-in maximized fit takes priority while waiting for
        // two stable observations and AX. If it fails, hide until the window
        // changes. A pause or a held button is not a failed attempt.
        let front = scan
            .candidates
            .iter()
            .find(|w| w.kind == Kind::Maximized)
            .copied();
        if self.completed != front {
            self.completed = None;
        }
        scan.covered && self.completed == front
    }
    fn observe(&mut self, current: &[Candidate], allowed: bool) -> Vec<Candidate> {
        if !allowed {
            self.previous.clear();
            return vec![];
        }
        let ready: Vec<_> = current
            .iter()
            .copied()
            .filter(|c| self.previous.contains(c))
            .collect();
        self.previous = current.to_vec();
        ready
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXValueCreate(kind: u32, value: Ptr) -> Ptr;
    fn AXValueGetValue(value: Ptr, kind: u32, out: *mut c_void) -> u8;
    fn CGEventSourceButtonState(source: i32, button: u32) -> bool;
}
fn mouse_down() -> bool {
    (0..32).any(|b| unsafe { CGEventSourceButtonState(0, b) })
}

// Moving a left/top tile before checking the actual size can push a
// non-resizable window off screen. Keep the opposite edge within its tile.
fn after_resize(before: Rect, next: Rect, actual: Rect) -> Option<Rect> {
    if (before.w, before.h) == (actual.w, actual.h) {
        return None;
    }
    let mut placed = Rect {
        x: next.x,
        y: next.y,
        ..actual
    };
    if next.x > before.x {
        placed.x = (before.x + before.w - actual.w).clamp(before.x, next.x);
    }
    if next.y > before.y {
        placed.y = (before.y + before.h - actual.h).clamp(before.y, next.y);
    }
    (placed != actual).then_some(placed)
}

impl Ax {
    fn pair(&self, key: &str, kind: u32) -> Option<[f64; 2]> {
        let value = self.attr(key)?;
        let mut pair = [0.; 2];
        // Both CGPoint and CGSize contain exactly two CGFloats on macOS.
        let ok = unsafe { AXValueGetValue(value.0, kind, pair.as_mut_ptr().cast()) };
        (ok != 0).then_some(pair)
    }
    pub(super) fn frame(&self) -> Option<Rect> {
        let [x, y] = self.pair("AXPosition", 1)?;
        let [w, h] = self.pair("AXSize", 2)?;
        Some(r(x, y, w, h))
    }
    fn write_pair(&self, name: &str, kind: u32, pair: [f64; 2]) -> bool {
        unsafe {
            let raw = AXValueCreate(kind, pair.as_ptr().cast());
            if raw.is_null() {
                return false;
            }
            let value = Self(raw);
            AXUIElementSetAttributeValue(self.0, &ns(name), value.0) == 0
        }
    }
    fn position(&self, rect: Rect) -> bool {
        self.write_pair("AXPosition", 1, [rect.x, rect.y])
    }
    fn resize(&self, rect: Rect) -> bool {
        self.write_pair("AXSize", 2, [rect.w, rect.h])
    }
    fn same(&self, other: &Self) -> bool {
        unsafe { CFEqual(self.0, other.0) != 0 }
    }
    fn standard(&self) -> bool {
        !self.flag("AXFullScreen")
            && !self.flag("AXMinimized")
            && self.attr("AXSubrole").is_some_and(|role| unsafe {
                mac::string(&*role.0.cast::<objc2::runtime::AnyObject>()) == "AXStandardWindow"
            })
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
struct Adjustment {
    original: Rect,
    measured: Rect,
}
impl Adjustment {
    fn new(original: Rect) -> Self {
        Self {
            original,
            measured: original,
        }
    }
    // Only a different placement can start a new adjustment. Once the
    // user moves the window, never restore the previous placement.
    fn begin(self, current: Rect) -> Option<Self> {
        self.should_attempt(current).then(|| Self::new(current))
    }
    fn record(&mut self, measured: Rect) {
        self.measured = measured;
    }
    fn should_attempt(self, current: Rect) -> bool {
        current != self.measured
    }
    fn restore_to(self, current: Rect) -> Option<Rect> {
        (current == self.measured && current != self.original).then_some(self.original)
    }
}

struct Change {
    target: Ax,
    key: (i32, u32),
    kind: Kind,
    adjustment: Adjustment,
}
impl Change {
    fn restore(self) {
        let Some(original) = self
            .target
            .frame()
            .and_then(|r| self.adjustment.restore_to(r))
        else {
            return;
        };
        if !self.target.standard() || !trusted() || mouse_down() {
            return;
        }
        let fitted = self.adjustment.measured;
        let moved = original.x != fitted.x || original.y != fitted.y;
        if moved && !self.target.position(original) {
            return;
        }
        if !self.target.resize(original) && moved {
            self.target.position(fitted);
        }
    }
}

struct Batch {
    area: DisplayArea,
    edge: Edge,
    candidates: Vec<Candidate>,
    cancelled: AtomicBool,
    done: AtomicBool,
}
impl Batch {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    fn run(&self, changes: &mut Vec<Change>) {
        let mut apps = std::collections::HashMap::<i32, Vec<Candidate>>::new();
        for &candidate in &self.candidates {
            if changes.iter().any(|entry| {
                entry.key == (candidate.pid, candidate.id)
                    && !entry.adjustment.should_attempt(candidate.frame)
            }) {
                continue;
            }
            apps.entry(candidate.pid).or_default().push(candidate);
        }
        for (pid, group) in apps {
            if self.cancelled() || !trusted() {
                break;
            }
            let raw = unsafe { AXUIElementCreateApplication(pid) };
            if raw.is_null() {
                continue;
            }
            let app = Ax(raw);
            unsafe {
                AXUIElementSetMessagingTimeout(app.0, 0.08);
            }
            // Preserve the opt-in focused-window path. Never infer focus
            // just from the front-to-back order of Quartz surfaces.
            if let Some(c) = group.iter().find(|c| c.kind == Kind::Maximized)
                && let Some(target) = app.attr("AXFocusedWindow")
            {
                unsafe {
                    AXUIElementSetMessagingTimeout(target.0, 0.08);
                }
                self.apply(*c, target, changes);
            }
            if !group.iter().any(|c| c.kind == Kind::Tiled) || self.cancelled() {
                continue;
            }
            let Some(list) = app.attr("AXWindows") else {
                continue;
            };
            let count = unsafe { CFArrayGetCount(list.0) };
            let mut windows = Vec::new();
            for i in 0..count {
                if self.cancelled() {
                    return;
                }
                let target = unsafe { Ax(CFRetain(CFArrayGetValueAtIndex(list.0, i))) };
                unsafe {
                    AXUIElementSetMessagingTimeout(target.0, 0.08);
                }
                if let Some(frame) = target.frame() {
                    windows.push((target, frame));
                }
            }
            for c in group.iter().filter(|c| c.kind == Kind::Tiled) {
                if let Some(target) = c.matching(&group, &windows) {
                    self.apply(*c, target.clone(), changes);
                }
            }
        }
    }
    fn apply(&self, c: Candidate, target: Ax, changes: &mut Vec<Change>) {
        if self.cancelled() || !target.standard() {
            return;
        }
        let Some(before) = target.frame() else { return };
        if !layout::near(before, c.frame, 2.) {
            return;
        }
        let Some(next) = c.kind.fit(before, self.area, self.edge) else {
            return;
        };
        let previous = changes.iter_mut().find(|entry| entry.target.same(&target));
        let mut adjustment = match &previous {
            Some(entry) => {
                let Some(next) = entry.adjustment.begin(before) else {
                    return;
                };
                next
            }
            None => Adjustment::new(before),
        };
        // An AX request can outlive the observation. Check the current
        // session's mouse buttons again immediately before writing.
        if self.cancelled() || !trusted() || mouse_down() {
            self.cancelled.store(true, Ordering::Relaxed);
            return;
        }
        let resized = target.resize(next);
        let mut measured = target.frame().unwrap_or(before);
        if resized
            && (before.x != next.x || before.y != next.y)
            && let Some(position) = after_resize(before, next, measured)
            && !self.cancelled()
            && trusted()
            && !mouse_down()
        {
            if !target.position(position) {
                target.resize(before);
            }
            measured = target.frame().unwrap_or(measured);
        }
        // Even success may be rounded to a cell grid or constrained by
        // a minimum size. Suppress unchanged refusals as well.
        adjustment.record(measured);
        let change = Change {
            target,
            key: (c.pid, c.id),
            kind: c.kind,
            adjustment,
        };
        if let Some(entry) = previous {
            *entry = change;
        } else {
            changes.push(change);
        }
    }
}

enum Job {
    Apply(Arc<Batch>),
    Keep(Modes),
    Finish(mpsc::Sender<()>),
}

fn worker(rx: mpsc::Receiver<Job>) {
    let mut changes: Vec<Change> = vec![];
    for job in rx {
        objc2::rc::autoreleasepool(|_| {
            if !trusted() {
                changes.clear();
            }
            match job {
                Job::Apply(batch) => {
                    batch.run(&mut changes);
                    batch.done.store(true, Ordering::Release);
                }
                Job::Keep(modes) => {
                    for change in changes.extract_if(.., |c| !modes.enabled(c.kind)) {
                        change.restore();
                    }
                }
                Job::Finish(done) => {
                    for change in changes.drain(..) {
                        change.restore();
                    }
                    let _ = done.send(());
                }
            }
        });
    }
}

#[derive(Default)]
pub struct WorkArea {
    sender: Option<mpsc::Sender<Job>>,
    pending: Option<Arc<Batch>>,
    samples: Samples,
    modes: Modes,
    bounds: Option<(Rect, Rect, Edge)>,
}
impl Drop for WorkArea {
    fn drop(&mut self) {
        self.pause();
    }
}
impl WorkArea {
    pub fn pause(&mut self) {
        if let Some(batch) = self.pending.take() {
            batch.cancelled.store(true, Ordering::Relaxed);
        }
        self.samples.previous.clear();
    }
    fn keep(&mut self, modes: Modes) {
        self.pause();
        self.samples.completed = None;
        if let Some(tx) = &self.sender {
            let _ = tx.send(Job::Keep(modes));
        }
    }
    pub fn configure(&mut self, c: &Config) {
        let modes = Modes::new(c);
        if self.modes != modes {
            self.keep(modes);
            self.modes = modes;
        }
    }
    pub fn update(&mut self, c: &Config, scan: &Overview, allowed: bool) -> bool {
        self.configure(c);
        let Some(area) = scan.area else {
            self.pause();
            return scan.covered;
        };
        if self
            .pending
            .as_ref()
            .is_some_and(|batch| batch.done.load(Ordering::Acquire))
        {
            let batch = self.pending.take().unwrap();
            if batch.cancelled() {
                self.samples.previous.clear();
            } else {
                self.samples.completed = batch
                    .candidates
                    .iter()
                    .find(|w| w.kind == Kind::Maximized)
                    .copied();
            }
        }
        // Transient menu bar / Dock changes in visibleFrame must not
        // restore and re-fit every window. Track the actual strip.
        let bounds = (area.screen, area.bar, c.edge);
        if self.bounds != Some(bounds) && allowed {
            self.keep(Modes::default());
            self.bounds = Some(bounds);
        }
        let covered = self.samples.covered(scan);
        let ready = self.samples.observe(&scan.candidates, allowed && !covered);
        if !allowed || covered {
            self.pause();
            return covered;
        }
        if let Some(batch) = &self.pending {
            // Do not queue a second batch behind a slow AX application.
            if batch.candidates.iter().all(|w| scan.candidates.contains(w)) {
                return covered;
            }
            self.pause();
            return covered;
        }
        if ready.is_empty() {
            return covered;
        }
        if self.sender.is_none() {
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("TenBar window fit".into())
                .spawn(move || worker(rx))
                .is_err()
            {
                return scan.covered;
            }
            self.sender = Some(tx);
        }
        let batch = Arc::new(Batch {
            area,
            edge: c.edge,
            candidates: ready,
            cancelled: AtomicBool::new(false),
            done: AtomicBool::new(false),
        });
        if self
            .sender
            .as_ref()
            .unwrap()
            .send(Job::Apply(batch.clone()))
            .is_ok()
        {
            self.pending = Some(batch);
        } else {
            self.sender = None;
        }
        covered
    }
    pub fn restore(&mut self) {
        // Only termination waits. Layout and polling never wait on AX.
        self.pause();
        if let Some(tx) = self.sender.take() {
            let (done, rx) = mpsc::channel();
            if tx.send(Job::Finish(done)).is_ok() {
                let _ = rx.recv_timeout(Duration::from_secs(2));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> DisplayArea {
        DisplayArea {
            screen: r(0., 0., 1440., 900.),
            visible: r(0., 28., 1440., 872.),
            bar: r(0., 860., 1440., 40.),
        }
    }

    #[test]
    fn two_unchanged_observations_per_window_even_across_apps() {
        let c = Config::default();
        let a = area();
        let left = Candidate::new(&c, a, 7, 40, r(0., 28., 720., 872.), true).unwrap();
        let right = Candidate::new(&c, a, 8, 41, r(720., 28., 720., 872.), false).unwrap();
        let mut samples = Samples::default();
        assert!(samples.observe(&[left, right], true).is_empty());
        assert_eq!(samples.observe(&[left, right], true), [left, right]);
        let moved = Candidate {
            frame: r(722., 28., 718., 872.),
            ..right
        };
        assert_eq!(samples.observe(&[left, moved], true), [left]);
        assert!(samples.observe(&[left, moved], false).is_empty());
        assert!(samples.observe(&[left, moved], true).is_empty());
        assert_eq!(samples.observe(&[left, moved], true), [left, moved]);
    }

    #[test]
    fn the_focused_option_waits_for_release_before_hiding_on_refusal() {
        let c = Config {
            fit_windows: true,
            ..Config::default()
        };
        let a = area();
        let front = Candidate::new(&c, a, 7, 40, a.visible, true).unwrap();
        let mut scan = Overview {
            covered: true,
            candidates: vec![front],
            ..Overview::default()
        };
        let mut samples = Samples::default();
        // A held button or open flyout postpones fitting, not a refusal.
        assert!(!samples.covered(&scan));
        assert!(samples.observe(&scan.candidates, false).is_empty());
        assert!(!samples.covered(&scan));
        assert!(samples.observe(&scan.candidates, true).is_empty());
        assert!(!samples.covered(&scan));
        assert_eq!(samples.observe(&scan.candidates, true), [front]);
        assert!(!samples.covered(&scan));
        samples.completed = Some(front);
        assert!(samples.covered(&scan));
        assert!(samples.observe(&scan.candidates, false).is_empty());
        assert!(samples.covered(&scan));
        scan.candidates.clear();
        assert!(samples.covered(&scan));
        assert!(samples.completed.is_none());
    }

    #[test]
    fn a_hidden_bar_does_not_sample_or_restore_tiles() {
        let c = Config::default();
        let a = area();
        let tile = Candidate::new(&c, a, 9, 12, r(0., 28., 720., 872.), false).unwrap();
        let mut scan = Overview {
            area: Some(a),
            candidates: vec![tile],
            ..Overview::default()
        };
        let mut work = WorkArea::default();
        assert!(!work.update(&c, &scan, true));
        assert_eq!(work.samples.previous, [tile]);
        scan.covered = true;
        assert!(work.update(&c, &scan, true));
        assert!(work.samples.previous.is_empty());
        scan.covered = false;
        assert!(!work.update(&c, &scan, false));
        assert!(work.samples.previous.is_empty());
        assert!(!work.update(&c, &scan, true));
        assert!(work.sender.is_none());
    }

    #[test]
    fn a_tiled_only_layout_never_cycles_between_fit_and_restore() {
        let mut config = Config::default();
        let a = area();
        let left = Candidate::new(&config, a, 7, 40, r(0., 28., 720., 872.), true).unwrap();
        let right = Candidate::new(&config, a, 8, 41, r(720., 28., 720., 872.), false).unwrap();
        let mut scan = Overview {
            area: Some(a),
            candidates: vec![left, right],
            ..Overview::default()
        };
        let mut work = WorkArea::default();
        work.update(&config, &scan, true);
        // Intercept jobs before any AX worker can start.
        let (tx, rx) = mpsc::channel();
        work.sender = Some(tx);
        work.update(&config, &scan, true);
        let Job::Apply(batch) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(batch.candidates, [left, right]);
        work.update(&config, &scan, true);
        assert!(rx.try_recv().is_err()); // still in flight
        batch.done.store(true, Ordering::Release);
        scan.candidates.clear(); // the adjusted windows no longer overlap
        for covered in [false, true, false] {
            scan.covered = covered;
            work.configure(&config);
            work.update(&config, &scan, !covered);
            assert!(rx.try_recv().is_err());
        }
        config.fit_tiled = false;
        work.configure(&config);
        let Job::Keep(modes) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(!modes.enabled(Kind::Tiled));
    }

    #[test]
    fn a_refusal_or_rounded_result_is_not_written_again() {
        let before = r(0., 28., 720., 872.);
        for measured in [before, r(0., 28., 720., 864.)] {
            let adjustment = Adjustment {
                original: before,
                measured,
            };
            assert!(!adjustment.should_attempt(measured));
            assert_eq!(
                adjustment.restore_to(measured),
                (before != measured).then_some(before)
            );
            let moved = Rect {
                x: 720.,
                ..measured
            };
            assert!(adjustment.should_attempt(moved));
            assert_eq!(adjustment.restore_to(moved), None);
        }
    }

    #[test]
    fn a_refused_resize_must_not_push_a_tile_off_the_opposite_edge() {
        let tile = r(0., 28., 720., 872.);
        let left = r(64., 28., 656., 872.);
        let top = r(0., 68., 720., 832.);
        for next in [left, top] {
            assert_eq!(after_resize(tile, next, tile), None);
            assert_eq!(after_resize(tile, next, next), None);
            let resized = Rect {
                x: tile.x,
                y: tile.y,
                ..next
            };
            assert_eq!(after_resize(tile, next, resized), Some(next));
        }
        let rounded = Rect { w: 660., ..tile };
        assert_eq!(
            after_resize(tile, left, rounded),
            Some(Rect { x: 60., ..rounded })
        );
        let rounded = Rect { h: 840., ..tile };
        assert_eq!(
            after_resize(tile, top, rounded),
            Some(Rect { y: 60., ..rounded })
        );
    }

    #[test]
    fn keep_the_first_frame_until_the_user_moves_the_window() {
        let first = r(0., 28., 720., 872.);
        let rounded = r(0., 28., 720., 840.);
        let mut adjustment = Adjustment::new(first);
        adjustment.record(rounded);
        adjustment.record(rounded);
        assert_eq!(adjustment.restore_to(rounded), Some(first));
        let moved = Rect { x: 720., ..first };
        assert_eq!(adjustment.restore_to(moved), None);
        let mut next = adjustment.begin(moved).unwrap();
        let fitted = Rect { h: 832., ..moved };
        next.record(fitted);
        assert_eq!(next.restore_to(fitted), Some(moved));
        assert!(next.begin(fitted).is_none());
    }

    #[test]
    fn require_one_visible_surface_and_one_ax_window_at_the_tile() {
        let left = r(0., 28., 720., 872.);
        let right = r(720., 28., 720., 872.);
        let candidate = Candidate::new(&Config::default(), area(), 9, 12, left, false).unwrap();
        let duplicate = Candidate {
            id: 13,
            ..candidate
        };
        let windows = [(1, left), (2, right)];
        assert_eq!(candidate.matching(&[candidate], &windows), Some(&1));
        assert_eq!(candidate.matching(&[candidate, duplicate], &windows), None);
        assert_eq!(
            candidate.matching(&[candidate], &[(1, left), (2, left)]),
            None
        );
        assert_eq!(candidate.matching(&[candidate], &[(1, right)]), None);
    }

    #[test]
    fn tiled_and_focused_options_are_independent_and_exclude_fullscreen() {
        let a = area();
        let tile = r(0., 28., 720., 872.);
        for tiled in [false, true] {
            for maximized in [false, true] {
                for auto in [false, true] {
                    let c = Config {
                        fit_tiled: tiled,
                        fit_windows: maximized,
                        auto_hide: auto,
                        ..Default::default()
                    };
                    let candidate = |frame, front| Candidate::new(&c, a, 7, 40, frame, front);
                    assert_eq!(candidate(tile, false).is_some(), tiled && !auto);
                    assert_eq!(candidate(a.visible, true).is_some(), maximized && !auto);
                    assert!(candidate(a.visible, false).is_none());
                    assert!(candidate(a.screen, true).is_none());
                    assert!(candidate(r(1440., 28., 720., 872.), false).is_none());
                    assert_eq!(Modes::new(&c).enabled(Kind::Tiled), tiled && !auto);
                    assert_eq!(Modes::new(&c).enabled(Kind::Maximized), maximized && !auto);
                }
            }
        }
    }
}
