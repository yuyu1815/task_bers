//! A large, click-through preview. The original apps keep their focus,
//! position, visibility, minimization state and stacking order throughout.
use super::{Bar, Fly, Hit};
use crate::{
    mac,
    paint::Scene,
    panel::Panel,
    windows::{self, CaptureError, Preview},
};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use tenbar::layout::{Rect, peek_display, r};

const DWELL: Duration = Duration::from_millis(420);
const REFRESH: Duration = Duration::from_millis(850);
pub(super) struct Layer {
    id: u32,
    next: Instant,
    missed: bool,
    receiver: Option<(Instant, Receiver<Preview>)>,
    panel: Option<Panel>,
}
impl Drop for Layer {
    fn drop(&mut self) {
        if let Some(panel) = &self.panel {
            panel.hide()
        }
    }
}
impl Bar {
    fn peek_target(&self, inside: bool) -> Option<usize> {
        if !inside
            || self.fly != Fly::Preview
            || self.demo
            || !self.capture
            || !self.config.previews
            || !self.config.window_peek
            || self.popup_down.is_some()
        {
            return None;
        }
        let Hit::Card(i) = self.hot.as_ref()? else {
            return None;
        };
        let card = self.cards.get(*i)?;
        let win = card.window.as_ref()?;
        (!card.app.hidden
            && self.images.get(&win.id).is_some()
            && !win.minimized
            && win.frame.w > 0.
            && win.frame.h > 0.)
            .then_some(*i)
    }

    pub(super) fn update_peek(&mut self, now: Instant, inside: bool) {
        let Some(i) = self.peek_target(inside) else {
            self.peek_layer = None;
            return;
        };
        let win = self.cards[i].window.as_ref().unwrap();
        if self
            .peek_layer
            .as_ref()
            .is_none_or(|layer| layer.id != win.id)
        {
            self.peek_layer = Some(Layer {
                id: win.id,
                next: now + DWELL,
                missed: false,
                receiver: None,
                panel: None,
            });
            return;
        }
        let layer = self.peek_layer.as_mut().unwrap();
        if let Some((sent, rx)) = &layer.receiver {
            match rx.try_recv() {
                Ok((id, Ok(img))) if id == win.id => {
                    layer.receiver = None;
                    let Some((screen, window)) = mac::primary_height().and_then(|height| {
                        peek_display(height, mac::screens().into_iter().map(|v| v.2), win.frame)
                    }) else {
                        self.peek_layer = None;
                        return;
                    };
                    let panel = layer.panel.get_or_insert_with(Panel::preview_layer);
                    panel.set(screen);
                    panel.update(surface(screen, window, img.ns_image()));
                    panel.show(false);
                    layer.missed = false;
                }
                Ok((_, Err(CaptureError::Permission))) => {
                    self.capture_denied();
                    return;
                }
                Ok((id, Err(reason))) if !reason.temporary() => {
                    self.peek_layer = None;
                    self.images.update(id, Err(reason));
                    self.draw_popup();
                    return;
                }
                Err(mpsc::TryRecvError::Empty)
                    if now.saturating_duration_since(*sent) < Duration::from_secs(3) => {}
                _ if layer.missed => {
                    self.peek_layer = None;
                    return;
                }
                _ => {
                    layer.missed = true;
                    layer.receiver = None;
                }
            }
        }
        if now >= layer.next && layer.receiver.is_none() {
            let (tx, rx) = mpsc::channel();
            windows::peek(self.cards[i].app.pid, win, tx);
            layer.receiver = Some((now, rx));
            layer.next = now + REFRESH;
        }
    }
}

pub(super) fn surface(screen: Rect, window: Rect, image: mac::Id) -> Scene {
    let mut scene = Scene::default();
    scene.background(r(0., 0., screen.w, screen.h), 0x0e1a24, 0.54);
    scene.image(window, image);
    scene.border(window, 0x99c9f1, 1.);
    scene
}
