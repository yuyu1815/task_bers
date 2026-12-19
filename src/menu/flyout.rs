//! Native borderless panels with one cascading submenu. Rows carry actions and
//! symbols separately, so keyboard handling never depends on translated labels.
use super::Command;
use crate::{
    Pointer,
    mac::Id,
    paint::{Scene, Theme, WHITE},
    panel::Panel,
    ui::{Bar, Fly, Hit},
};
use std::time::{Duration, Instant};
use tenbar::layout::{Rect, r};

const MENU_WIDTH: f64 = 298.;
const PADDING: f64 = 5.;
#[derive(Clone)]
pub struct Row {
    pub name: String,
    pub tag: usize,
    pub checked: bool,
    pub sub: Vec<Row>,
    pub glyph: &'static str,
}
impl Row {
    pub fn new(name: impl Into<String>, tag: usize, checked: bool) -> Self {
        Self {
            name: name.into(),
            tag,
            checked,
            sub: vec![],
            glyph: "",
        }
    }
    pub fn sep() -> Self {
        Self::new("", 0, false)
    }
    pub fn group(name: &str, sub: Vec<Self>) -> Self {
        Self {
            sub,
            ..Self::new(name, 0, false)
        }
    }
    pub fn icon(mut self, glyph: &'static str) -> Self {
        self.glyph = glyph;
        self
    }
    fn enabled(&self) -> bool {
        self.tag != 0 || !self.sub.is_empty()
    }
    fn height(&self) -> f64 {
        if self.name.is_empty() {
            9.
        } else if self.enabled() {
            34.
        } else {
            26.
        }
    }
}
fn height(rows: &[Row]) -> f64 {
    2. * PADDING + rows.iter().map(Row::height).sum::<f64>()
}
fn bounds(rows: &[Row], frame: Rect) -> Vec<Rect> {
    let mut y = PADDING;
    let scale = ((frame.h - 2. * PADDING) / (height(rows) - 2. * PADDING).max(1.)).min(1.);
    rows.iter()
        .map(|row| {
            let top = y;
            y += (row.height() * scale).floor();
            r(3., top, frame.w - 6., y - top)
        })
        .collect()
}
fn step(rows: &[Row], index: Option<usize>, back: bool) -> Option<usize> {
    let n = rows.len();
    if n == 0 {
        return None;
    }
    let mut i = index.unwrap_or(if back { 0 } else { n - 1 });
    for _ in 0..n {
        i = (i + if back { n - 1 } else { 1 }) % n;
        if rows[i].enabled() {
            return Some(i);
        }
    }
    None
}

#[derive(Default)]
pub struct Menu {
    pub(super) rows: Vec<Row>,
    pub(super) app_icon: Option<Id>,
    pub(super) point: Option<(f64, f64)>,
    pub(super) start: Option<StartPosition>,
    child: Option<Panel>,
    parent: Option<usize>,
    selected: Option<usize>,
    child_down: Option<usize>,
    dwell: Option<(usize, Instant)>,
    keyboard_at: Option<(f64, f64)>,
}
pub(super) struct StartPosition {
    pub(super) offset: usize,
    pub(super) tiles: usize,
    pub(super) editing: bool,
}
impl Menu {
    #[cfg(debug_assertions)]
    pub(crate) fn test_row(&self, tag: usize) -> usize {
        self.rows.iter().position(|r| r.tag == tag).unwrap()
    }
    #[cfg(debug_assertions)]
    pub(crate) fn snapshot_child(&self, file: &str) {
        assert!(self.parent.is_some());
        self.child.as_ref().unwrap().snapshot(file);
    }
    pub fn reset(&mut self) {
        self.close_child();
        self.keyboard_at = None;
        self.rows.clear();
        self.dwell = None;
        self.app_icon = None;
        self.point = None;
        self.start = None;
    }
    pub fn has_focus(&self) -> bool {
        self.parent.is_some() && self.child.as_ref().is_some_and(Panel::key)
    }
    pub fn tracking(&self, x: f64, y: f64) -> bool {
        self.parent.is_some()
            && (self.child_down.is_some()
                || self.child.as_ref().is_some_and(|p| p.frame.contains(x, y)))
    }
    pub fn size(&self, max: f64) -> (f64, f64) {
        (MENU_WIDTH, height(&self.rows).min(max))
    }
    pub fn place(&self, mut p: Rect, screen: Rect) -> Rect {
        if let Some((x, y)) = self.point {
            p.x = if x + p.w <= screen.x + screen.w {
                x
            } else {
                x - p.w
            };
            p.y = if y - p.h >= screen.y { y - p.h } else { y };
            p.x = p.x.max(screen.x).min(screen.x + screen.w - p.w);
            p.y = p.y.max(screen.y).min(screen.y + screen.h - p.h);
        }
        p
    }
    fn close_child(&mut self) {
        if self.parent.is_some()
            && let Some(panel) = &self.child
        {
            panel.hide()
        }
        self.parent = None;
        self.selected = None;
        self.child_down = None;
    }
    fn child_at(&self, x: f64, y: f64) -> Option<usize> {
        let rows = &self.rows.get(self.parent?)?.sub;
        let frame = self.child.as_ref()?.frame;
        bounds(rows, frame)
            .iter()
            .enumerate()
            .find(|(i, b)| b.contains(x, y) && rows[*i].enabled())
            .map(|(i, _)| i)
    }
    fn paint_child(&self, t: &Theme) {
        if let Some(panel) = &self.child
            && let Some(index) = self.parent
        {
            let mut s = Scene::default();
            paint(
                &mut s,
                t,
                &self.rows[index].sub,
                panel.frame,
                self.selected,
                None,
            );
            panel.update(s);
        }
    }
}
impl Bar {
    pub fn menu_scene(&mut self, s: &mut Scene, t: &Theme) {
        let selected = if let Some(Hit::Menu(i)) = self.hot {
            Some(i)
        } else {
            self.menu.parent
        };
        let frame = self.pop.frame;
        paint(
            s,
            t,
            &self.menu.rows,
            frame,
            selected,
            self.menu.app_icon.as_ref(),
        );
        for (i, b) in bounds(&self.menu.rows, frame).into_iter().enumerate() {
            if self.menu.rows[i].enabled() {
                self.hits.push((Hit::Menu(i), b))
            }
        }
    }
    fn open_child(&mut self, i: usize, keyboard: bool) {
        let Some(row) = self.menu.rows.get(i) else {
            return;
        };
        if row.sub.is_empty() {
            return;
        }
        let root = self.pop.frame;
        let anchor = bounds(&self.menu.rows, root)[i];
        let w = MENU_WIDTH.min(self.screen.w);
        let h = height(&row.sub).min(self.screen.h);
        let x = if root.x + root.w + w > self.screen.x + self.screen.w {
            root.x - w + 2.
        } else {
            root.x + root.w - 2.
        };
        let y = root.y + root.h - anchor.y + PADDING - h;
        let frame = r(
            x.max(self.screen.x).min(self.screen.x + self.screen.w - w),
            y.max(self.screen.y).min(self.screen.y + self.screen.h - h),
            w,
            h,
        );
        self.menu.parent = Some(i);
        self.menu.selected = if keyboard {
            step(&row.sub, None, false)
        } else {
            None
        };
        let panel = self.menu.child.get_or_insert_with(Panel::child);
        if !self.demo {
            panel.material(self.config.light, self.config.transparent);
        }
        panel.set(frame);
        self.menu.paint_child(&Theme::new(self.config.light));
        if !self.demo {
            self.menu.child.as_ref().unwrap().show(false)
        }
        self.draw_popup();
    }
    pub fn track_menu(&mut self, x: f64, y: f64) {
        // A stationary pointer must not undo a Left/Escape command by
        // reopening the submenu after the ordinary hover delay.
        if self.menu.keyboard_at == Some((x, y)) {
            return;
        }
        self.menu.keyboard_at = None;
        if self.menu.parent.is_some()
            && let Some(panel) = &self.menu.child
            && panel.frame.contains(x, y)
        {
            let frame = panel.frame;
            let hit = self.menu.child_at(x - frame.x, frame.y + frame.h - y);
            if hit != self.menu.selected {
                self.menu.selected = hit;
                self.menu.paint_child(&Theme::new(self.config.light));
            }
            self.menu.dwell = None;
            return;
        }
        if let Some(Hit::Menu(i)) = self.hot {
            if self.menu.parent == Some(i) {
                self.menu.dwell = None;
                return;
            }
            if let Some((index, time)) = self.menu.dwell
                && index == i
            {
                if time.elapsed() >= Duration::from_millis(260) {
                    self.menu.dwell = None;
                    self.menu.close_child();
                    if self.menu.rows.get(i).is_some_and(|r| !r.sub.is_empty()) {
                        self.open_child(i, false)
                    }
                }
            } else {
                self.menu.dwell = Some((i, Instant::now()));
            }
        } else {
            self.menu.dwell = None
        }
    }
    pub fn child_mouse(&mut self, x: f64, y: f64, kind: Pointer) {
        if self.fly != Fly::Jump {
            return;
        }
        let hit = self.menu.child_at(x, y);
        match kind {
            Pointer::Down => self.menu.child_down = hit,
            Pointer::Up => {
                if self.menu.child_down.take() == hit && hit.is_some() {
                    self.menu.selected = hit;
                    self.choose_child();
                }
            }
            Pointer::Wheel(d) => self.menu_key(if d > 0. { 126 } else { 125 }),
            _ => {}
        }
    }
    fn choose_child(&mut self) {
        if let (Some(parent), Some(index)) = (self.menu.parent, self.menu.selected)
            && let Some(row) = self.menu.rows.get(parent).and_then(|r| r.sub.get(index))
        {
            self.run_menu_command(row.tag)
        }
    }
    fn run_menu_command(&mut self, tag: usize) {
        if let Some(cmd) = self.menu_commands.get(tag).cloned()
            && !matches!(cmd, Command::None)
        {
            if matches!(cmd, Command::Pin(..)) {
                self.return_to_start();
            } else {
                self.dismiss();
            }
            self.command(cmd)
        }
    }
    fn return_to_start(&mut self) {
        let origin = self.menu.start.take();
        self.dismiss();
        if let Some(origin) = origin {
            self.start();
            self.offset = origin
                .offset
                .min(self.launcher.index.len().saturating_sub(self.rows()));
            self.launcher.tile_offset = origin.tiles;
            self.launcher.edit_tiles = origin.editing;
            self.draw_popup();
        }
    }
    pub fn menu_click(&mut self, index: usize) {
        let Some(row) = self.menu.rows.get(index) else {
            return;
        };
        if row.sub.is_empty() {
            self.run_menu_command(row.tag)
        } else {
            self.open_child(index, false)
        }
    }
    pub fn menu_key(&mut self, code: u16) {
        self.menu.keyboard_at = Some(crate::mac::mouse());
        self.menu.dwell = None;
        let theme = Theme::new(self.config.light);
        if let Some(parent) = self.menu.parent {
            match code {
                53 | 123 => {
                    self.menu.close_child();
                    self.hot = Some(Hit::Menu(parent));
                    self.draw_popup();
                }
                36 | 76 | 49 => self.choose_child(),
                125 | 126 | 48 => {
                    self.menu.selected =
                        step(&self.menu.rows[parent].sub, self.menu.selected, code == 126);
                    self.menu.paint_child(&theme);
                }
                _ => {}
            }
            return;
        }
        let current = if let Some(Hit::Menu(i)) = self.hot {
            Some(i)
        } else {
            None
        };
        match code {
            53 => self.return_to_start(),
            36 | 76 | 49 | 124 => {
                if let Some(i) = current {
                    if !self.menu.rows[i].sub.is_empty() {
                        self.open_child(i, true)
                    } else if code != 124 {
                        self.menu_click(i)
                    }
                }
            }
            125 | 126 | 48 => {
                self.hot = step(&self.menu.rows, current, code == 126).map(Hit::Menu);
                self.draw_popup();
            }
            _ => {}
        }
    }
}
fn paint(
    s: &mut Scene,
    t: &Theme,
    rows: &[Row],
    frame: Rect,
    selected: Option<usize>,
    icon: Option<&Id>,
) {
    let full = r(0., 0., frame.w, frame.h);
    let light = t.fg != WHITE;
    s.background(full, if light { 0xf6f8fa } else { 0x27343c }, 0.87);
    for (i, b) in bounds(rows, frame).into_iter().enumerate() {
        let row = &rows[i];
        if row.name.is_empty() {
            s.fill(
                b.at(12., (b.h / 2.).floor(), b.w - 24., 1.),
                if light { 0xc8cdd1 } else { 0x53616a },
            );
            continue;
        }
        let hot = selected == Some(i);
        let danger = row.glyph == "force";
        if hot {
            s.fill(
                b,
                if danger {
                    0xc42b1c
                } else if light {
                    0xe0e7ed
                } else {
                    0x46545e
                },
            )
        }
        let fg = if danger {
            if hot {
                WHITE
            } else if light {
                0x9e221a
            } else {
                0xffb9b1
            }
        } else {
            t.fg
        };
        if !row.enabled() {
            s.text(b.at(14., 0., b.w - 24., b.h), &row.name, t.hint, 12.);
            continue;
        }
        let glyph = if row.checked {
            "check"
        } else if danger {
            "power"
        } else {
            row.glyph
        };
        let rect = b.at(3., 0., 34., b.h);
        if glyph == "app"
            && let Some(img) = icon
        {
            s.image(rect.center(21., 21.), img.clone());
        } else if !glyph.is_empty() {
            s.glyph(glyph, rect.center(16., 16.), fg);
        }
        if !row.sub.is_empty() {
            s.glyph("right", b.at(b.w - 25., (b.h - 13.) / 2., 13., 13.), fg);
        }
        s.text(b.at(40., 0., b.w - 62., b.h), &row.name, fg, 13.);
    }
    s.border(full, t.line, 1.);
}
