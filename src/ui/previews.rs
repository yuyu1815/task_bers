//! A single in-flight request per page. Replacing a page drops its receiver,
//! so neither a slow callback nor a failed refresh can revive stale images.
use super::{Bar, Fly, mpsc};
use crate::windows::{self, Image};
use std::time::{Duration, Instant};
use tenbar::layout::preview::Strip;

pub(super) struct Batch<T = Image> {
    receiver: mpsc::Receiver<(u32, T)>,
    pending: Vec<u32>,
}

impl<T> Batch<T> {
    /// A slow first frame must survive the regular 850 ms refresh. Only
    /// expire the request if the callbacks actually stall.
    fn poll(&mut self, elapsed: Duration, mut receive: impl FnMut(u32, T)) -> bool {
        loop {
            match self.receiver.try_recv() {
                Ok((id, image)) => {
                    if let Some(i) = self.pending.iter().position(|&key| key == id) {
                        self.pending.swap_remove(i);
                        receive(id, image);
                    }
                    if self.pending.is_empty() {
                        return true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => return true,
                Err(mpsc::TryRecvError::Empty) => return elapsed >= Duration::from_secs(6),
            }
        }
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

    pub(super) fn request_previews(&mut self) {
        self.preview_time = Instant::now();
        self.receiver = None;
        if self.demo || !self.capture || !self.config.previews {
            return;
        }
        let targets: Vec<_> = self
            .cards
            .iter()
            .skip(self.offset)
            .take(self.card_count())
            .filter_map(|card| Some((card.app.pid, card.window.as_ref()?)))
            .filter(|(_, window)| window.id != 0)
            .collect();
        let pending: Vec<_> = targets.iter().map(|(_, w)| w.id).collect();
        self.images.retain(|id, _| pending.contains(id));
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

    pub(super) fn poll_previews(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.preview_time);
        let mut redraw = false;
        if let Some(batch) = &mut self.receiver
            && batch.poll(elapsed, |id, image| {
                self.images.insert(id, image.ns_image());
                redraw = true;
            })
        {
            // Dropped, no longer shareable or unavailable. Never leave
            // the previous pixels on screen for an unavailable window.
            for id in &batch.pending {
                self.images.remove(id);
                redraw = true;
            }
            self.receiver = None;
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
    fn slow_images_arrive_once_and_only_for_requested_windows() {
        let (send, receiver) = mpsc::channel();
        let mut batch = Batch {
            receiver,
            pending: vec![1, 2],
        };
        let mut images = Vec::new();
        let mut receive = |id, image| images.push((id, image));
        assert!(!batch.poll(Duration::from_millis(900), &mut receive));
        send.send((31, "unrelated")).unwrap();
        send.send((2, "second")).unwrap();
        send.send((2, "duplicate")).unwrap();
        assert!(!batch.poll(Duration::from_secs(1), &mut receive));
        assert_eq!(batch.pending, [1]);
        send.send((1, "first")).unwrap();
        assert!(batch.poll(Duration::from_secs(2), &mut receive));
        assert_eq!(images, [(2, "second"), (1, "first")]);
        assert!(batch.pending.is_empty());
    }

    #[test]
    fn interrupted_and_timed_out_batches_identify_stale_images() {
        let (send, receiver) = mpsc::channel();
        let mut batch = Batch {
            receiver,
            pending: vec![1, 2],
        };
        send.send((2, ())).unwrap();
        drop(send);
        assert!(batch.poll(Duration::from_secs(1), |_, _| {}));
        assert_eq!(batch.pending, [1]);
        let (_send, receiver) = mpsc::channel::<(u32, ())>();
        let mut stalled = Batch {
            receiver,
            pending: vec![10],
        };
        assert!(stalled.poll(Duration::from_secs(6), |_, _| {}));
        assert_eq!(stalled.pending, [10]);
    }
}
