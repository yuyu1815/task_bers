use super::*;
use crate::paint::{BLUE, Scene, WHITE};
use crate::panel::Node;
mod steps;
use steps::{StepLayout, clipped};
const INK: u32 = 0x141414;
const GRAY: u32 = 0x555555;
const LINK: u32 = 0x006fc6;
const SIDE: u32 = 0xe6e6e6;
const START: f64 = 111.;
const TOP: f64 = 99.;

fn wrap(text: &str, width: f64) -> Vec<String> {
    let mut lines = vec![];
    let mut s = String::new();
    let mut used = 0.;
    for c in text.chars() {
        let n = if c.is_ascii() { 8.5 } else { 14.5 };
        if !s.is_empty() && used + n > width {
            lines.push(std::mem::take(&mut s));
            used = 0.;
        }
        used += n;
        s.push(c);
    }
    lines.push(s);
    lines
}
fn height(r: &Row, w: f64, room: f64) -> f64 {
    let n = wrap(&r.title, w).len().saturating_sub(1) as f64;
    match r.kind {
        Kind::Hidden => 0.,
        Kind::Step(ref step) => StepLayout::new(r, step, w, room).height,
        Kind::Section => 62.,
        Kind::Indicator { .. } => 60.,
        Kind::Text | Kind::Link(_) => 36. + 20. * n,
        Kind::Switch(..) => 66. + 20. * n,
        Kind::Choice(..) => 84. + 20. * n,
    }
}
fn lines(s: &mut Scene, label: &str, rect: Rect, fg: u32) -> f64 {
    let mut offset = 0.;
    for line in wrap(label, rect.w) {
        s.text(rect.at(0., offset, rect.w, 21.), line, fg, 14.);
        offset += 20.;
    }
    offset
}
pub(super) fn homes() -> [Page; 8] {
    [
        Page::Taskbar,
        Page::Area,
        Page::Keys,
        Page::Start,
        Page::Preview,
        Page::Colors,
        Page::Access,
        Page::Update,
    ]
}

impl Preferences {
    pub(super) fn narrow(&self) -> bool {
        self.panel.frame.w < 726.
    }
    fn home(&self) -> bool {
        self.page == Page::Home && self.filter.trim().is_empty()
    }
    pub(super) fn side_width(&self) -> f64 {
        if self.home() || self.page.detail() || (self.narrow() && !self.compact_open) {
            0.
        } else {
            320.
        }
    }
    fn body_x(&self) -> f64 {
        if self.page == Page::Setup {
            ((self.panel.frame.w - 736.) / 2.).floor().max(26.)
        } else if self.narrow() || self.page.detail() || self.home() {
            24.
        } else {
            344.
        }
    }
    fn body_width(&self) -> f64 {
        if self.page == Page::Setup {
            return self.panel.frame.w - self.body_x() * 2.;
        }
        (self.panel.frame.w - self.body_x() - 30.).min(650.)
    }
    fn body_bottom(&self) -> f64 {
        self.panel.frame.h - if self.page == Page::Setup { 62. } else { 0. }
    }
    pub(super) fn thumb(&self) -> (Rect, f64) {
        let h = (self.body_bottom() - 108.).max(1.);
        let len = (h * h / (self.max_scroll + h)).max(34.);
        let travel = (h - len).max(0.);
        let y = 100. + travel * self.scroll / self.max_scroll.max(1.);
        (r(self.panel.frame.w - 9., y, 4., len), travel)
    }
    fn row_top(&self, index: usize) -> f64 {
        let w = self.body_width();
        START
            + self
                .rows
                .iter()
                .take(index)
                .map(|row| height(row, w, self.body_bottom() - TOP))
                .sum::<f64>()
    }
    pub(super) fn ensure_focus(&mut self, _b: &Bar, t: Target) {
        let h = self.body_bottom();
        if let Target::Page(page) = t {
            if self.home() || self.page.detail() || page == Page::Home {
                return;
            }
            let y = Page::SIDE.iter().position(|p| *p == page).unwrap_or(0) as f64 * 48. + 199.;
            self.sidebar_scroll = self.sidebar_scroll.max(y + 52. - h).min((y - 194.).max(0.));
            return;
        }
        let index = match t {
            Target::Item(i) | Target::Action(i, _) => Some(i),
            Target::Up(j) | Target::Down(j) | Target::Remove(j) => self
                .rows
                .iter()
                .position(|row| matches!(row.kind,Kind::Indicator{index:Some(k),..} if k==j)),
            _ => None,
        };
        if let Some(i) = index {
            let mut top = self.row_top(i);
            let mut bottom = top + height(&self.rows[i], self.body_width(), h - TOP);
            if let Kind::Step(ref step) = self.rows[i].kind
                && bottom - top > h - START - 6.
            {
                let layout = StepLayout::new(&self.rows[i], step, self.body_width(), h - TOP);
                if let Target::Action(_, j) = t {
                    top += layout.buttons[j].y;
                    bottom = top + 32.;
                } else {
                    bottom = top + layout.header;
                }
            }
            self.scroll = self.scroll.max(bottom - h + 6.).min(top - START).max(0.);
        }
    }
    fn control(&mut self, s: &mut Scene, t: Target, b: Rect, active: bool) -> bool {
        if !active {
            return false;
        }
        self.targets.push((t, b));
        if self.page == Page::Setup {
            self.setup_control(t, b);
        }
        if self.focus == Some(t) {
            s.border(b, INK, 1.);
        }
        self.hot == Some(t)
    }
    pub(super) fn draw(&mut self, b: &Bar) {
        if !self.shown {
            return;
        }
        self.targets.clear();
        self.reading.clear();
        let (w, h) = (self.panel.frame.w, self.panel.frame.h);
        let mut s = Scene::default();
        s.fill(r(0., 0., w, h), WHITE);
        if self.side_width() == 0. && !self.home() {
            self.panel.field_frame(None);
        }
        if self.home() {
            self.home_page(&mut s, w, h);
        } else {
            self.body(&mut s, b, w, self.body_bottom());
            if self.page == Page::Setup {
                self.setup_footer(&mut s, b, h);
            }
            if self.side_width() > 0. {
                // The compact pane is modal to the contents behind it.
                if self.narrow() {
                    self.targets.clear();
                }
                self.sidebar(&mut s, h);
            } else if !self.page.detail() {
                let open = r(0., 40., 48., 48.);
                if self.control(&mut s, Target::Side, open, true) {
                    s.fill(open, 0xececec);
                }
                s.glyph("menu", open.center(18., 18.), INK);
            }
        }
        self.header(&mut s, w);
        if self.dropdown.is_some() {
            self.show_choices(&mut s, h);
        }
        s.border(r(0., 0., w, h), 0x888888, 1.);
        self.reading.sort_by(|a, b| {
            a.frame
                .y
                .total_cmp(&b.frame.y)
                .then(a.frame.x.total_cmp(&b.frame.x))
        });
        self.panel.accessibility(&self.reading, self.focus);
        self.panel.update(s);
    }
    fn header(&mut self, s: &mut Scene, w: f64) {
        let back = self.page != Page::Home || !self.previous.is_empty() || !self.filter.is_empty();
        if back {
            let b = r(0., 0., 48., 32.);
            let over = self.control(s, Target::Back, b, true);
            if over {
                s.fill(b, BLUE);
            }
            s.glyph("back", b.center(16., 16.), if over { WHITE } else { INK });
        }
        s.text(
            r(if back { 64. } else { 15. }, 0., 212., 32.),
            "設定",
            INK,
            13.,
        );
        for (i, (t, g)) in [
            (Target::Close, "close"),
            (
                Target::Zoom,
                if self.restored.is_some() {
                    "restore"
                } else {
                    "maximize"
                },
            ),
            (Target::Minimize, "minimize"),
        ]
        .into_iter()
        .enumerate()
        {
            let a = r(w - (i + 1) as f64 * 46., 0., 46., 32.);
            let hover = self.control(s, t, a, true);
            if hover {
                s.fill(
                    a,
                    if t == Target::Close {
                        0xe81123
                    } else {
                        0xe5e5e5
                    },
                );
            }
            s.glyph(
                g,
                a.center(13., 13.),
                if hover && t == Target::Close {
                    WHITE
                } else {
                    INK
                },
            );
        }
    }
    fn search(&mut self, s: &mut Scene, b: Rect) {
        let over = self.control(s, Target::Search, b, true);
        s.fill(b, WHITE);
        s.border(
            b,
            if !self.filter.is_empty() {
                BLUE
            } else if over {
                INK
            } else {
                0x919191
            },
            2.,
        );
        let field = b.at(8., 6., b.w - 43., 22.);
        self.panel.field_frame(Some(field));
        let glyph = if self.filter.is_empty() {
            "search"
        } else {
            self.control(s, Target::Clear, b.at(b.w - 30., 1., 29., 30.), true);
            "close"
        };
        s.glyph(glyph, b.at(b.w - 25., 8., 16., 16.), GRAY);
    }
    fn sidebar(&mut self, s: &mut Scene, h: f64) {
        s.fill(r(0., 0., 320., h), SIDE);
        if self.narrow() {
            s.fill(r(320., 0., 1., h), 0x989898);
        }
        let home = r(0., 48., 320., 48.);
        if self.control(s, Target::Page(Page::Home), home, true) {
            s.fill(home, 0xd7d9db);
        }
        s.glyph("home", r(16., 64., 17., 17.), INK);
        s.text(r(48., 48., 216., 48.), "ホーム", INK, 14.);
        self.search(s, r(16., 104., 288., 32.));
        s.heading(r(16., 150., 284., 33.), "個人用設定", INK, 14.);
        self.sidebar_max = (199. + Page::SIDE.len() as f64 * 48. + 6. - h).max(0.);
        self.sidebar_scroll = self.sidebar_scroll.min(self.sidebar_max).max(0.);
        s.clip(r(0., 194., 320., (h - 194.).max(0.)));
        for (i, page) in Page::SIDE.into_iter().enumerate() {
            let y = 199. + i as f64 * 48. - self.sidebar_scroll.round();
            let area = r(0., y, 320., 48.);
            let t = Target::Page(page);
            let active = self.page == page && self.filter.is_empty();
            if self.hot == Some(t) {
                s.fill(
                    area,
                    if self.down == Some(t) {
                        0xbac0c4
                    } else {
                        0xd7d7d7
                    },
                );
            }
            if active {
                s.fill(r(0., y + 12., 4., 24.), BLUE);
            }
            let (name, glyph, _) = page.info();
            s.glyph(glyph, area.at(16., 15., 18., 18.), INK);
            s.text(area.at(48., 0., 267., 48.), name, INK, 14.);
            if y + 48. > 194. && y < h {
                self.control(
                    s,
                    t,
                    r(0., y.max(194.), 320., (y + 48.).min(h) - y.max(194.)),
                    true,
                );
            }
        }
        s.unclip();
    }
    fn home_page(&mut self, s: &mut Scene, w: f64, h: f64) {
        let short = h < 600.;
        let title_height = if short { 42. } else { 64. };
        let y = if short { 32. } else { 48. };
        s.center(
            r(0., y, w, title_height),
            "設定",
            INK,
            if short { 23. } else { 30. },
        );
        self.search(
            s,
            r(((w - 340.) / 2.).floor(), y + title_height + 6., 340., 32.),
        );
        let cols = if w >= 760. { 3 } else { 2 };
        let available = (w - 56.).min(940.);
        let width = (available / cols as f64).floor();
        let x0 = ((w - available) / 2.).floor();
        let y0 = y + title_height + if short { 48. } else { 80. };
        let step = ((h - y0 - 10.) / (homes().len().div_ceil(cols) as f64))
            .clamp(54., 112.)
            .floor();
        for (i, page) in homes().into_iter().enumerate() {
            let x = x0 + width * (i % cols) as f64;
            let y = y0 + step * (i / cols) as f64;
            let area = r(x, y, width - 6., step - 4.);
            let target = Target::Page(page);
            if self.control(s, target, area, true) {
                s.border(area, 0xbdbdbd, 2.);
            }
            let (title, glyph, desc) = page.info();
            s.glyph(glyph, r(x + 14., y + 14., 25., 25.), LINK);
            s.text(r(x + 51., y + 8., area.w - 56., 25.), title, INK, 16.);
            s.text(r(x + 51., y + 32., area.w - 56., 20.), desc, GRAY, 12.);
        }
    }
    fn body(&mut self, s: &mut Scene, b: &Bar, w: f64, h: f64) {
        let x = self.body_x();
        let width = self.body_width();
        let title = if !self.filter.is_empty() {
            "検索結果"
        } else {
            self.page.info().0
        };
        let tx = if self.page.detail() {
            let t = r(0., 43., 54., 48.);
            if self.control(s, Target::Page(Page::Home), t, true) {
                s.fill(t, 0xe9e9e9);
            }
            s.glyph("home", t.center(18., 18.), INK);
            x.max(60.)
        } else if self.narrow() {
            56.
        } else {
            x
        };
        let size = if self.page.detail() {
            ((w - tx - 20.) / (title.chars().count() as f64)).clamp(16., 26.)
        } else {
            27.
        };
        let heading = r(tx, 45., w - tx - 12., 49.);
        s.text(heading, title, INK, size);
        if self.page == Page::Setup {
            self.reading.push(Node::heading(title, heading));
        }
        self.max_scroll = (self.row_top(self.rows.len()) + 28. - h).max(0.);
        self.scroll = self.scroll.clamp(0., self.max_scroll);
        s.clip(r(0., TOP, w, (h - TOP).max(1.)));
        let mut y = START - self.scroll.round();
        for i in 0..self.rows.len() {
            let h0 = height(&self.rows[i], width, h - TOP);
            if y >= h {
                break;
            }
            if h0 > 0. && y + h0 > TOP {
                let row = self.rows[i].clone();
                if self.page == Page::Setup
                    && matches!(row.kind, Kind::Text | Kind::Section)
                    && (y < TOP - 1. || y + h0 - 8. > h)
                {
                    y += h0;
                    continue;
                }
                let fg = if row.disabled { 0x858585 } else { INK };
                let target = Target::Item(i);
                let over = self.hot == Some(target);
                let a = r(x, y, width, h0);
                if self.page == Page::Setup {
                    let visible = clipped(a, h);
                    match row.kind {
                        Kind::Section => self.reading.push(Node::heading(&row.title, visible)),
                        Kind::Text => self.reading.push(Node::text(&row.title, visible)),
                        Kind::Switch(..) if row.disabled => self
                            .reading
                            .push(Node::text("自動更新は利用できません", visible)),
                        _ => (),
                    }
                }
                let control = match row.kind {
                    Kind::Hidden => None,
                    Kind::Step(ref step) => {
                        self.draw_step(s, i, &row, step, a);
                        None
                    }
                    Kind::Section => {
                        s.text(a.at(0., 15., width, 38.), row.title, INK, 20.);
                        None
                    }
                    Kind::Text => {
                        lines(s, &row.title, a.at(0., 3., width, 24.), GRAY);
                        None
                    }
                    Kind::Link(_) => {
                        let ht = lines(
                            s,
                            &row.title,
                            a.at(0., 6., width, 24.),
                            if row.disabled {
                                GRAY
                            } else if over {
                                INK
                            } else {
                                LINK
                            },
                        );
                        Some(a.at(
                            -2.,
                            3.,
                            (row.title.chars().count() as f64 * 14. + 10.).min(width),
                            ht + 6.,
                        ))
                    }
                    Kind::Switch(on, _) => {
                        let ht = lines(s, &row.title, a, fg);
                        let t = a.at(0., ht + 6., 44., 20.);
                        s.toggle(t, on, !row.disabled, over);
                        s.text(
                            t.at(56., -2., 62., 24.),
                            if on { "オン" } else { "オフ" },
                            fg,
                            14.,
                        );
                        Some(t.at(-4., -4., 104., 28.))
                    }
                    Kind::Choice(items, selected) => {
                        let ht = lines(s, &row.title, a, fg);
                        let box_ = a.at(0., ht + 7., width.min(340.), 32.);
                        s.border(box_, if over { INK } else { 0x969696 }, 2.);
                        if let Some((label, _)) = items.get(selected) {
                            s.text(box_.at(11., 0., box_.w - 45., 32.), label, fg, 14.);
                        }
                        s.glyph("down", box_.at(box_.w - 30., 7., 18., 18.), GRAY);
                        Some(box_)
                    }
                    Kind::Indicator {
                        icon, on, index, ..
                    } => {
                        let img = a.at(0., 6., 40., 40.);
                        if let Some(path) = icon.app_path() {
                            s.fill(img, 0xe5eff9);
                            s.image(
                                img.center(34., 34.),
                                self.icons
                                    .entry(path.into())
                                    .or_insert_with(|| mac::icon(path))
                                    .clone(),
                            );
                        } else {
                            s.fill(img, if row.disabled { 0xaaaaaa } else { BLUE });
                            let symbol = match icon {
                                Source::TenBar => "start",
                                Source::Network => b.network.glyph(),
                                Source::Sound => b.sound_glyph(),
                                _ => icon.glyph(),
                            };
                            s.glyph(symbol, img.center(18., 18.), WHITE);
                        }
                        let offset = if index.is_some() {
                            (width - 208.).clamp(175., 296.)
                        } else {
                            (width - 120.).clamp(175., 296.)
                        };
                        let t = a.at(offset, 16., 44., 20.);
                        s.text(
                            a.at(
                                52.,
                                if row.hint.is_empty() { 6. } else { 3. },
                                offset - 59.,
                                if row.hint.is_empty() { 40. } else { 23. },
                            ),
                            row.title,
                            fg,
                            14.,
                        );
                        if !row.hint.is_empty() {
                            s.text(a.at(52., 26., offset - 59., 20.), row.hint, GRAY, 13.);
                        }
                        s.toggle(t, on, !row.disabled, over);
                        s.text(
                            t.at(56., -2., 46., 24.),
                            if on { "オン" } else { "オフ" },
                            fg,
                            14.,
                        );
                        if let Some(z) = index {
                            for (n, (tt, glyph, enabled)) in [
                                (Target::Up(z), "arrowup", z > 0),
                                (Target::Down(z), "arrowdown", z + 1 < b.config.tray.len()),
                                (Target::Remove(z), "close", icon.app_path().is_some()),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if !enabled {
                                    continue;
                                }
                                let rect = t.at(101. + n as f64 * 32., -6., 30., 32.);
                                if rect.y < TOP || rect.y + rect.h > h {
                                    continue;
                                }
                                let hover = self.control(s, tt, rect, true);
                                if hover {
                                    s.fill(rect, if n == 2 { 0xc42b1c } else { 0xe3e3e3 })
                                }
                                s.glyph(
                                    glyph,
                                    rect.center(15., 15.),
                                    if hover && n == 2 { WHITE } else { INK },
                                );
                            }
                        }
                        Some(t.at(-4., -5., 99., 30.))
                    }
                };
                if let Some(mut button) = control {
                    if button.y < TOP {
                        button.h -= TOP - button.y;
                        button.y = TOP;
                    }
                    button.h = button.h.min(h - button.y);
                    if button.h > 0. {
                        self.control(s, target, button, !row.disabled);
                    }
                }
            }
            y += h0;
        }
        s.unclip();
        if self.max_scroll > 0. {
            let wide = self.control(s, Target::Scroll, r(w - 15., TOP, 15., h - TOP), true)
                || self.scroll_grab.is_some();
            let (mut t, _) = self.thumb();
            if wide {
                s.fill(r(w - 14., TOP, 14., h - TOP), 0xf1f1f1);
                t.x -= 3.;
                t.w = 9.;
            }
            s.fill(t, if wide { 0x898989 } else { 0xababad });
        }
    }
    fn show_choices(&mut self, s: &mut Scene, h: f64) {
        let mut menu = self.dropdown.unwrap();
        let Some((_, b)) = self
            .targets
            .iter()
            .find(|i| i.0 == Target::Item(menu.row))
            .copied()
        else {
            self.dropdown = None;
            return;
        };
        let Some(Row {
            kind: Kind::Choice(list, _),
            ..
        }) = self.rows.get(menu.row)
        else {
            self.dropdown = None;
            return;
        };
        let count = list.len();
        let capacity = (((h - 56.) / 36.).floor() as usize).clamp(1, count);
        menu.selected = menu.selected.min(count - 1);
        menu.first = menu
            .first
            .min(menu.selected)
            .max((menu.selected + 1).saturating_sub(capacity));
        self.dropdown = Some(menu);
        let height = capacity as f64 * 36. + 8.;
        let top =
            (b.y - 6. - (menu.selected - menu.first) as f64 * 36.).clamp(35., h - height - 5.);
        let rect = r(b.x, top, b.w, height);
        s.fill(rect.at(2., 3., b.w, height), 0xd8d8d8);
        s.fill(rect, 0xf2f2f2);
        s.border(rect, 0xa9a9a9, 1.);
        for (j, (label, _)) in list.iter().enumerate().skip(menu.first).take(capacity) {
            let a = rect.at(1., 4. + (j - menu.first) as f64 * 36., rect.w - 2., 36.);
            let t = Target::Pick(j);
            if self.hot == Some(t) {
                s.fill(a, 0xd0d0d0);
            } else if j == menu.selected {
                s.fill(a, 0xb6d9f5);
            }
            s.text(a.at(10., 0., a.w - 18., 36.), label, INK, 14.);
            self.targets.push((t, a));
        }
    }
}
