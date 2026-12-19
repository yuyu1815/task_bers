//! A large, click-through preview. The original apps keep their focus,
//! position, visibility, minimization state and stacking order throughout.
use super::{Bar, Fly, Hit};
use crate::{
    mac,
    paint::Scene,
    panel::Panel,
    windows::{self, Preview},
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
    last_image: Instant,
    receiver: Option<Receiver<Preview>>,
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
            && self.images.contains_key(&win.id)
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
                last_image: now,
                receiver: None,
                panel: None,
            });
            return;
        }
        let layer = self.peek_layer.as_mut().unwrap();
        if let Some(rx) = &layer.receiver {
            match rx.try_recv() {
                Ok((id, img)) if id == win.id => {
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
                    layer.last_image = now;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                _ => layer.receiver = None,
            }
        }
        if now.duration_since(layer.last_image) > Duration::from_secs(3) {
            self.peek_layer = None;
            return;
        }
        if now >= layer.next && layer.receiver.is_none() {
            let (tx, rx) = mpsc::channel();
            windows::peek(self.cards[i].app.pid, win, tx);
            layer.receiver = Some(rx);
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
