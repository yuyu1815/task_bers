//! A single in-flight request per page. Replacing a page drops its receiver,
//! so neither a slow callback nor a failed refresh can revive stale images.
use super::{Bar, Fly, mpsc};
use crate::windows::{self, CaptureError, Image};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tenbar::layout::{Rect, near, preview::Strip};

// Only plain metadata leaves the lookup thread. Never use a hash alone
// as proof of identity, or take a replacement window at the same index.
#[derive(Clone)]
pub(super) struct Identity {
    key: (i32, u64),
    id: u32,
    title: String,
    frame: Rect,
}
impl Identity {
    fn new(pid: i32, w: &windows::Window) -> Self {
        Self {
            key: (pid, w.token()),
            id: w.id,
            title: w.title.clone(),
            frame: w.frame,
        }
    }
    fn resolved<'a>(&self, fresh: &'a [Self]) -> Option<&'a Self> {
        let mut matches = fresh.iter().filter(|w| w.key == self.key);
        let window = matches.next()?;
        if window.id == 0 || matches.next().is_some() {
            return None;
        }
        let (old, new) = (self.title.trim(), window.title.trim());
        let consistent = if old.is_empty() || new.is_empty() {
            near(self.frame, window.frame, 2.)
        } else {
            old == new && (self.frame == Rect::default() || near(self.frame, window.frame, 12.))
        };
        consistent.then_some(window)
    }
}

fn lookup(pids: Vec<i32>) -> Option<mpsc::Receiver<Vec<Identity>>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("TenBar preview IDs".into())
        .spawn(move || {
            objc2::rc::autoreleasepool(|_| {
                let mut fresh = Vec::new();
                for (pid, group) in windows::for_apps(&pids) {
                    fresh.extend(
                        group
                            .iter()
                            .filter(|w| w.ax.is_some())
                            .map(|w| Identity::new(pid, w)),
                    );
                }
                let _ = tx.send(fresh);
            });
        })
        .ok()?;
    Some(rx)
}

// A flag belongs to one already displayed image, only for this page.
pub(crate) struct Images<T>(HashMap<u32, (T, bool)>);

impl<T> Default for Images<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}
impl<T> Images<T> {
    pub(crate) fn get(&self, id: &u32) -> Option<&T> {
        self.0.get(id).map(|(image, _)| image)
    }
    pub(super) fn update(&mut self, id: u32, result: Result<T, CaptureError>) {
        match result {
            Ok(image) => {
                self.0.insert(id, (image, false));
            }
            Err(CaptureError::Permission) => self.0.clear(),
            Err(reason) => {
                if reason.temporary()
                    && let Some((_, missed @ false)) = self.0.get_mut(&id)
                {
                    *missed = true;
                } else {
                    self.0.remove(&id);
                }
            }
        }
    }
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
    #[cfg(debug_assertions)]
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(super) struct Batch<T = Image> {
    receiver: mpsc::Receiver<(u32, Result<T, CaptureError>)>,
    pending: Vec<u32>,
}

impl<T> Batch<T> {
    /// A slow first frame must survive the regular 850 ms refresh. Only
    /// expire the request if the callbacks actually stall.
    fn poll(
        &mut self,
        elapsed: Duration,
        mut receive: impl FnMut(u32, Result<T, CaptureError>),
    ) -> bool {
        let reason = loop {
            match self.receiver.try_recv() {
                Ok((id, result)) => {
                    if let Some(i) = self.pending.iter().position(|&key| key == id) {
                        self.pending.swap_remove(i);
                        receive(id, result);
                    }
                    if self.pending.is_empty() {
                        return true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => break CaptureError::Interrupted,
                Err(mpsc::TryRecvError::Empty) if elapsed >= Duration::from_secs(6) => {
                    break CaptureError::Timeout;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
            }
        };
        for id in self.pending.drain(..) {
            receive(id, Err(reason));
        }
        true
    }
}

impl Bar {
    pub(crate) fn preview_layout(&self) -> Strip {
        Strip::new(
            self.config.edge,
            self.screen,
            self.bar.frame,
            self.cards
                .iter()
                .map(|card| card.window.as_ref().map(|w| w.frame).unwrap_or_default()),
        )
    }

    pub(super) fn switch_preview_page(&mut self, offset: usize) {
        self.hot = None;
        self.peek_layer = None;
        if offset != self.offset {
            self.popup_down = None;
            self.offset = offset;
            self.request_previews();
        }
        self.draw_popup();
    }

    fn refresh_ids(&mut self) {
        let Some(rx) = &self.preview_ids else { return };
        let fresh = match rx.try_recv() {
            Ok(fresh) => fresh,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => vec![],
        };
        self.preview_ids = None;
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        let mut occupied = HashSet::new();
        for card in &self.cards {
            if let Some(w) = &card.window
                && w.ax.is_some()
            {
                let key = (card.app.pid, w.token());
                if !seen.insert(key) {
                    duplicates.insert(key);
                }
                occupied.insert(w.id);
            }
        }
        let mut recovered = HashSet::new();
        for card in &mut self.cards {
            let Some(w) = &mut card.window else { continue };
            if w.id != 0 || w.ax.is_none() {
                continue;
            }
            let old = Identity::new(card.app.pid, w);
            if !duplicates.contains(&old.key)
                && let Some(new) = old.resolved(&fresh)
                && occupied.insert(new.id)
            {
                w.id = new.id;
                w.frame = new.frame;
                recovered.insert((card.app.pid, new.id));
            }
        }
        if recovered.is_empty() {
            return;
        }
        // The same surface may have had a CG-only fallback card.
        let selected = self
            .cards
            .get(self.selected)
            .and_then(|card| Some((card.app.pid, card.window.as_ref()?.id)))
            .filter(|(_, id)| *id != 0);
        self.cards.retain(|card| {
            !card
                .window
                .as_ref()
                .is_some_and(|w| w.ax.is_none() && recovered.contains(&(card.app.pid, w.id)))
        });
        self.selected = selected
            .and_then(|(pid, id)| {
                self.cards.iter().position(|card| {
                    card.app.pid == pid && card.window.as_ref().is_some_and(|w| w.id == id)
                })
            })
            .unwrap_or_else(|| self.selected.min(self.cards.len().saturating_sub(1)));
        self.popup_down = None;
        self.peek_layer = None;
        self.hot = None;
        self.last_mouse = None;
        if self.fly == Fly::Preview {
            let strip = self.preview_layout();
            self.offset = strip.page(self.selected).start;
            self.position(strip.size.0, strip.size.1);
        } else {
            let (cols, rows) =
                tenbar::layout::view_grid(self.pop.frame.w, self.pop.frame.h, self.cards.len());
            self.offset = tenbar::layout::grid_offset(self.offset, self.selected, cols, rows);
        }
        self.draw_popup();
    }

    pub(super) fn request_previews(&mut self) {
        self.preview_time = Instant::now();
        self.receiver = None;
        if self.demo || !self.capture || !self.config.previews {
            return;
        }
        self.refresh_ids();
        let mut unresolved = Vec::new();
        let targets: Vec<_> = self
            .cards
            .iter()
            .skip(self.offset)
            .take(self.card_count())
            .filter_map(|card| Some((card.app.pid, card.window.as_ref()?)))
            .filter(|(pid, window)| {
                if window.id == 0 && window.ax.is_some() && !unresolved.contains(pid) {
                    unresolved.push(*pid);
                }
                window.id != 0
            })
            .collect();
        if self.preview_ids.is_none() && !unresolved.is_empty() {
            self.preview_ids = lookup(unresolved);
        }
        let pending: Vec<_> = targets.iter().map(|(_, w)| w.id).collect();
        self.images.0.retain(|id, _| pending.contains(id));
        if !targets.is_empty() {
            let (send, receiver) = mpsc::channel();
            windows::capture(&targets, send);
            self.receiver = Some(Batch { receiver, pending });
        }
    }

    pub(crate) fn awaiting_image(&self, id: u32) -> bool {
        self.receiver
            .as_ref()
            .is_some_and(|batch| batch.pending.contains(&id))
    }

    pub(super) fn capture_denied(&mut self) {
        if !self.demo {
            windows::capture_denied();
        }
        self.capture = false;
        self.dismiss();
        self.refresh_preferences();
    }

    pub(super) fn poll_previews(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.preview_time);
        let mut redraw = false;
        let mut denied = false;
        if let Some(batch) = &mut self.receiver
            && batch.poll(elapsed, |id, result| {
                if let Err(reason) = &result {
                    denied |= *reason == CaptureError::Permission;
                    if cfg!(debug_assertions) {
                        eprintln!("ScreenCaptureKit window {id}: {reason:?}");
                    }
                }
                self.images.update(id, result.map(|image| image.ns_image()));
                redraw = true;
            })
        {
            self.receiver = None;
        }
        if denied {
            self.capture_denied();
            return;
        }
        if redraw {
            self.draw_popup();
        }
        let refresh = if self.fly == Fly::View { 2000 } else { 850 };
        if self.receiver.is_none() && elapsed >= Duration::from_millis(refresh) {
            self.request_previews();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_good_frame_survives_one_failure_but_not_two_in_a_row() {
        let mut images = Images::default();
        images.update(42, Ok("first"));
        images.update(42, Err(CaptureError::Timeout));
        assert_eq!(images.get(&42), Some(&"first"));
        images.update(42, Ok("second"));
        images.update(42, Err(CaptureError::Capture(Some(-1))));
        assert_eq!(images.get(&42), Some(&"second"));
        images.update(42, Err(CaptureError::Interrupted));
        assert_eq!(images.get(&42), None);
    }

    #[test]
    fn missing_windows_wrong_owners_and_revoked_access_remove_pixels_immediately() {
        let mut images = Images::default();
        for id in [1, 2, 3, 4] {
            images.update(id, Ok("picture"));
        }
        images.update(1, Err(CaptureError::MissingWindow));
        images.update(2, Err(CaptureError::WrongOwner));
        assert!(images.get(&1).is_none() && images.get(&2).is_none());
        assert_eq!(images.get(&3), Some(&"picture"));
        images.update(3, Err(CaptureError::Permission));
        assert!(images.get(&3).is_none() && images.get(&4).is_none());
        images.update(1, Ok("another"));
        images.clear();
        assert!(images.get(&1).is_none());
    }

    #[test]
    fn a_late_id_must_belong_to_the_same_unique_window() {
        let old = Identity {
            key: (9, 77),
            id: 0,
            title: "記事".to_owned(),
            frame: tenbar::layout::r(20., 20., 800., 600.),
        };
        let fresh = Identity {
            id: 42,
            ..old.clone()
        };
        assert_eq!(old.resolved(std::slice::from_ref(&fresh)).unwrap().id, 42);
        let other = Identity {
            key: (10, 77),
            ..fresh.clone()
        };
        assert!(old.resolved(&[other]).is_none());
        let unrelated = Identity {
            title: "別の窓".to_owned(),
            ..fresh.clone()
        };
        assert!(old.resolved(&[unrelated]).is_none());
        let distant = Identity {
            frame: tenbar::layout::r(1020., 20., 800., 600.),
            ..fresh.clone()
        };
        assert!(old.resolved(&[distant]).is_none());
        let other = Identity {
            key: (9, 78),
            ..fresh.clone()
        };
        assert!(old.resolved(&[other]).is_none());
        let other = Identity {
            id: 43,
            ..fresh.clone()
        };
        assert!(old.resolved(&[fresh, other]).is_none());
    }

    #[test]
    fn slow_images_arrive_once_and_only_for_requested_windows() {
        let (send, receiver) = mpsc::channel();
        let mut batch = Batch {
            receiver,
            pending: vec![1, 2],
        };
        let mut images = Vec::new();
        let mut receive = |id, image| images.push((id, image));
        assert!(!batch.poll(Duration::from_millis(900), &mut receive));
        send.send((31, Ok("unrelated"))).unwrap();
        send.send((2, Ok("second"))).unwrap();
        send.send((2, Ok("duplicate"))).unwrap();
        assert!(!batch.poll(Duration::from_secs(1), &mut receive));
        assert_eq!(batch.pending, [1]);
        send.send((1, Ok("first"))).unwrap();
        assert!(batch.poll(Duration::from_secs(2), &mut receive));
        assert_eq!(images, [(2, Ok("second")), (1, Ok("first"))]);
        assert!(batch.pending.is_empty());
    }

    #[test]
    fn interrupted_and_timed_out_batches_identify_stale_images() {
        let (send, receiver) = mpsc::channel();
        let mut batch = Batch {
            receiver,
            pending: vec![1, 2],
        };
        send.send((2, Ok(()))).unwrap();
        drop(send);
        let mut results = vec![];
        assert!(batch.poll(Duration::from_secs(1), |id, result| {
            results.push((id, result))
        }));
        assert_eq!(results, [(2, Ok(())), (1, Err(CaptureError::Interrupted))]);
        let (_send, receiver) = mpsc::channel::<(u32, Result<(), CaptureError>)>();
        let mut stalled = Batch {
            receiver,
            pending: vec![10],
        };
        assert!(stalled.poll(Duration::from_secs(6), |id, result| {
            results.push((id, result))
        }));
        assert_eq!(results.last(), Some(&(10, Err(CaptureError::Timeout))));
    }
}
