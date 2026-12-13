use super::*;
use crate::{
    paint::{Scene, Theme},
    preferences::Page,
};
use tenbar::tray::{self, Source};

#[derive(Default)]
pub(super) struct Indicators {
    slots: Vec<usize>,
    keyboard: bool,
    from_keyboard: bool,
    down: Option<(usize, f64, f64)>,
    dragging: Option<usize>,
    target: Option<Item>,
}

impl Bar {
    pub(crate) fn indicator_name(&self, source: &Source) -> String {
        if let Source::App(path) = source
            && let Some(a) = self
                .catalog
                .iter()
                .chain(&self.apps)
                .find(|a| &a.path == path)
        {
            return a.name.clone();
        }
        if *source == Source::Power
            && let Some(value) = self.battery
        {
            return value.label();
        }
        source.label()
    }
    pub(super) fn drop_indicator(&mut self, path: &str, item: Option<Item>) -> bool {
        if let Some(t) = item
            && (t == Item::Tray || tray::index(&self.config, t).is_some())
        {
            let target = tray::index(&self.config, t).map(|i| self.config.tray[i].source.clone());
            let i = tray::insert(&mut self.config, Source::App(path.into()), t != Item::Tray);
            let before =
                target.and_then(|s| self.config.tray.iter().position(|e| e.source.same(&s)));
            tray::move_to(&mut self.config, i, before, t != Item::Tray);
            self.save();
            return true;
        }
        false
    }
    pub(super) fn select_first_indicator(&mut self) {
        self.indicators.from_keyboard = true;
        self.indicators.keyboard = true;
        self.draw_popup();
    }
    pub(super) fn measure_indicators(&mut self) -> (f64, f64) {
        self.indicators = Indicators {
            slots: tray::overflow(&self.config, &self.cells),
            ..Default::default()
        };
        let (cols, rows) = tray::grid(self.indicators.slots.len());
        (cols as f64 * 40., rows.min(6) as f64 * 40.)
    }
    pub(crate) fn draw_indicator(&mut self, s: &mut Scene, i: usize, b: Rect, fg: u32) {
        let Some(entry) = self.config.tray.get(i) else {
            return;
        };
        let icon = b.center(17., 17.);
        match &entry.source {
            Source::App(path) | Source::Extra { path, .. } => {
                let path = path.clone();
                s.image(b.center(21., 21.), self.icon(&path))
            }
            Source::Network => s.glyph(self.network.glyph(), icon, fg),
            Source::Sound => s.glyph(self.sound_glyph(), icon, fg),
            Source::Language => s.center(b, self.input.label(), fg, 15.),
            Source::TenBar => {
                s.fill(b.center(17., 17.), 0x0078d7);
                s.glyph("start", b.center(13., 13.), 0xffffff);
            }
            Source::Power => {
                if let Some(v) = self.battery {
                    s.battery(b, v, fg);
                } else {
                    s.glyph("battery", icon, fg);
                }
            }
            Source::Bluetooth => {
                s.dot(b.center(17., 17.), 0x0078d7);
                s.glyph("bluetooth", b.center(11., 13.), 0xffffff);
            }
            other => s.glyph(other.glyph(), icon, fg),
        }
    }
    pub(crate) fn indicator_panel(&mut self, s: &mut Scene, t: &Theme) {
        let list = self.indicators.slots.clone();
        let (cols, _) = tray::grid(list.len());
        let frame = self.pop.frame;
        s.background(
            r(0., 0., frame.w, frame.h),
            if self.config.light {
                0xf4f4f4
            } else {
                0x282828
            },
            0.77,
        );
        let mut tip = None;
        for (pos, i) in list
            .into_iter()
            .enumerate()
            .skip(self.offset)
            .take(cols * 6)
        {
            let slot = pos - self.offset;
            let a = r(
                (slot % cols) as f64 * 40.,
                (slot / cols) as f64 * 40.,
                40.,
                40.,
            );
            let over = self.hit(Hit::Indicator(i), a);
            let focus = self.indicators.keyboard && pos == self.selected;
            if over || focus {
                s.fill(a, t.hover);
                if focus {
                    s.border(a.inset(1.), t.fg, 1.);
                }
                if over {
                    tip = self
                        .config
                        .tray
                        .get(i)
                        .map(|e| self.indicator_name(&e.source));
                }
            }
            self.draw_indicator(s, i, a, t.fg);
        }
        self.pop.tooltip(tip.as_deref());
        s.border(r(0., 0., frame.w, frame.h), t.line, 1.);
    }
    pub(super) fn indicator_key(&mut self, code: u16) {
        let n = self.indicators.slots.len();
        if n == 0 || code == 53 {
            let focus = self.indicators.from_keyboard;
            self.dismiss();
            if focus {
                self.navigate(true, false);
            }
            return;
        }
        let (cols, _) = tray::grid(n);
        self.indicators.keyboard = true;
        let i = self.selected.min(n - 1);
        match code {
            36 | 49 | 76 => {
                self.open_indicator(self.indicators.slots[i], false);
                return;
            }
            109 | 110 => {
                self.indicator_menu(self.indicators.slots[i], false);
                return;
            }
            123 | tenbar::launcher::BACK_TAB => self.selected = (i + n - 1) % n,
            124 | 48 => self.selected = (i + 1) % n,
            125 => self.selected = if i + cols < n { i + cols } else { i % cols },
            126 => {
                self.selected = if i >= cols {
                    i - cols
                } else {
                    i + ((n - 1 - i) / cols) * cols
                }
            }
            115 => self.selected = 0,
            119 => self.selected = n - 1,
            _ => return,
        }
        let line = self.selected / cols;
        self.offset = (self.offset / cols).min(line).max(line.saturating_sub(5)) * cols;
        self.hot = None;
        self.draw_popup()
    }
    pub(crate) fn open_indicator(&mut self, i: usize, menu: bool) {
        let Some(entry) = self.config.tray.get(i).cloned() else {
            return;
        };
        self.dismiss();
        match entry.source {
            Source::TenBar => self.show_preferences(Page::Taskbar),
            Source::Power => self.action(Hit::Url(crate::menu::BATTERY_URL), false),
            Source::Bluetooth => self.action(Hit::Url(crate::menu::BT_URL), false),
            Source::App(path) => self.action(Hit::Launch(path), false),
            src @ Source::Extra { .. } => self.open_extra(src, menu),
            src => self.activate_item(src.item(i), false, false),
        }
    }
    pub(super) fn indicator_held(&self) -> bool {
        self.indicators.down.is_some()
    }
    pub(crate) fn indicator_mark(&self) -> Option<Item> {
        self.indicators
            .target
            .or_else(|| self.drag.as_ref().and(self.hover))
            .filter(|t| *t == Item::Tray || tray::index(&self.config, *t).is_some())
    }
    pub(crate) fn indicator_pressed(&self, item: Item) -> bool {
        self.fly != Fly::Tray
            && self
                .indicators
                .down
                .is_some_and(|(i, _, _)| tray::index(&self.config, item) == Some(i))
    }
    pub(super) fn indicator_pointer(&mut self, popup: bool, x: f64, y: f64, kind: Pointer) -> bool {
        if !popup && self.down.is_some() {
            return false;
        }
        let hit = if popup {
            if self.fly != Fly::Tray {
                return false;
            }
            if let Some(Hit::Indicator(i)) = self.hit_at(x, y) {
                Some(i)
            } else {
                None
            }
        } else {
            let item = self.item_at(x, y);
            if item.is_some_and(|i| tray::index(&self.config, i).is_some())
                && layout::grip(&self.config, self.bar.frame).is_some_and(|g| g.contains(x, y))
                && self.indicators.down.is_none()
            {
                return false;
            }
            item.and_then(|t| tray::index(&self.config, t))
        };
        if !popup && hit.is_none() && self.indicators.down.is_none() {
            return false;
        }
        match kind {
            Pointer::Down => {
                if let Some(i) = hit {
                    if !popup && self.fly == Fly::Tip {
                        self.dismiss();
                    }
                    self.indicators.down = Some((i, x, y));
                    if !popup {
                        self.draw_bar();
                    }
                }
            }
            Pointer::Drag => {
                if let Some((i, sx, sy)) = self.indicators.down
                    && (x - sx).abs() + (y - sy).abs() > 5.
                {
                    self.indicators.dragging = Some(i);
                    let (bx, by) = self.to_bar(popup, x, y);
                    self.indicators.target = self.item_at(bx, by);
                    self.draw_bar()
                }
            }
            Pointer::Up => {
                let Some((from, _, _)) = self.indicators.down.take() else {
                    return popup;
                };
                self.indicators.target = None;
                if !popup {
                    self.draw_bar();
                }
                if self.indicators.dragging.take().is_some() {
                    let (bx, by) = self.to_bar(popup, x, y);
                    let to = self.item_at(bx, by);
                    if to == Some(Item::Tray) {
                        tray::move_to(&mut self.config, from, None, false);
                    } else if let Some(i) = to.and_then(|item| tray::index(&self.config, item)) {
                        if from != i {
                            let before = i + usize::from(from < i);
                            tray::move_to(&mut self.config, from, Some(before), true);
                        }
                    } else if popup
                        && let Some(i) = hit
                        && i != from
                    {
                        tray::move_to(
                            &mut self.config,
                            from,
                            Some(i + usize::from(from < i)),
                            false,
                        );
                    } else if popup
                        && r(0., 0., self.bar.frame.w, self.bar.frame.h).contains(bx, by)
                    {
                        tray::move_to(&mut self.config, from, None, true);
                    } else {
                        self.draw_bar();
                        return true;
                    }
                    self.save();
                } else if hit == Some(from) {
                    if popup {
                        self.open_indicator(from, false);
                    } else if let Some(e) = self.config.tray.get(from) {
                        self.activate_item(e.source.item(from), false, false);
                    }
                }
            }
            Pointer::Right => {
                if let Some(i) = hit {
                    self.indicator_menu(i, true)
                } else {
                    self.show_preferences(Page::Icons)
                }
            }
            Pointer::Wheel(delta) if popup => {
                let n = self.indicators.slots.len();
                let (cols, rows) = tray::grid(n);
                self.offset = (self.offset / cols)
                    .saturating_add_signed(if delta > 0. { -1 } else { 1 })
                    .min(rows.saturating_sub(6))
                    * cols;
                if n > 0 {
                    self.selected = self
                        .selected
                        .clamp(self.offset, (self.offset + cols * 6).min(n) - 1);
                    self.hot = self.hit_at(x, y);
                }
                self.draw_popup()
            }
            _ => return popup,
        }
        true
    }
    fn to_bar(&self, popup: bool, x: f64, y: f64) -> (f64, f64) {
        if !popup {
            return (x, y);
        }
        let p = self.pop.frame;
        let b = self.bar.frame;
        (x + p.x - b.x, y + b.y + b.h - p.y - p.h)
    }
    pub(super) fn clear_indicator_drag(&mut self) {
        self.indicators.down = None;
        self.indicators.target = None;
        self.indicators.dragging = None;
        self.pop.tooltip(None);
    }
}
