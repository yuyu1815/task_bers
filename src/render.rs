use crate::{
    menu,
    paint::{BLUE, Scene, Theme, WHITE},
    ui::{Bar, Fly, Hit, OptionKey},
};
use tenbar::{
    calendar,
    layout::{Item, Rect, r},
    model::Edge,
};

fn task_line(edge: Edge, b: Rect, full: bool) -> Rect {
    let pad = if full { 0. } else { 3. };
    match edge {
        Edge::Left => b.at(0., pad, 3., b.h - 2. * pad),
        Edge::Right => b.at(b.w - 3., pad, 3., b.h - 2. * pad),
        Edge::Top => b.at(pad, 0., b.w - 2. * pad, 3.),
        Edge::Bottom => b.at(pad, b.h - 3., b.w - 2. * pad, 3.),
    }
}
impl Bar {
    pub fn draw_bar(&mut self) {
        let scene = self.bar_scene();
        self.bar.update(scene);
    }
    pub(crate) fn sound_glyph(&self) -> &'static str {
        match self.sound {
            Some((_, true)) => "mute",
            Some((v, _)) if v < 0.01 => "mute",
            Some((v, _)) if v < 0.34 => "quiet",
            Some((v, _)) if v < 0.67 => "medium",
            _ => "sound",
        }
    }
    fn bar_scene(&mut self) -> Scene {
        use Item::*;
        let mut s = Scene::default();
        let t = Theme::new(self.config.light);
        let v = self.config.edge.vertical();
        let frame = self.bar.frame;
        let full = r(0., 0., frame.w, frame.h);
        s.background(full, t.bg, 0.73);
        if self.hidden {
            return s;
        }
        let small = self.config.small;
        for (item, b) in self.cells.clone() {
            let over = self.hover == Some(item);
            let pressed =
                self.down.is_some_and(|(i, _, _)| item == i) || self.indicator_pressed(item);
            let open = self.anchor == Some(item) && self.fly != Fly::Tip;
            let hovered = over || open;
            if pressed || open {
                s.fill(b, t.active)
            } else if over {
                s.fill(b, t.hover)
            }
            match item {
                Start => s.glyph(
                    "start",
                    b.center(16., 16.),
                    if hovered { 0x29a5f6 } else { t.fg },
                ),
                Search if !v && b.w >= 130. => {
                    s.fill(b, WHITE);
                    if hovered {
                        s.border(b, if open { BLUE } else { 0x9c9c9c }, 2.)
                    }
                    s.glyph("search", b.at(11.5, 12., 16.5, 16.), 0x171717);
                    if self.demo || self.fly != Fly::Search || self.query.is_empty() {
                        s.text(
                            b.at(38.5, 1., b.w - 45., b.h),
                            if self.fly == Fly::Search && !self.query.is_empty() {
                                &self.query
                            } else {
                                "ここに入力して検索"
                            },
                            0x202020,
                            12.75,
                        );
                    }
                }
                Search => s.glyph("search", b.center(18., 18.), t.fg),
                View => s.task_view(b, t.fg),
                Tray => s.glyph("tray", b.center(16., 16.), t.fg),
                Extra(i) => self.draw_indicator(&mut s, i, b, t.fg),
                Network => s.glyph(self.network.glyph(), b.center(17., 17.), t.fg),
                Language => s.center(b, self.input.label(), t.fg, 16.),
                Sound => s.glyph(self.sound_glyph(), b.center(17., 17.), t.fg),
                Actions => s.glyph("actions", b.center(18., 18.), t.fg),
                Clock => {
                    if !v && b.h >= 60. {
                        let clock = b.center(b.w, 51.);
                        for (i, text) in [
                            self.time.clock(self.config.seconds),
                            format!(
                                "{}曜日",
                                calendar::weekday(self.time.year, self.time.month, self.time.day)
                            ),
                            self.time.date(),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            s.center(clock.at(0., i as f64 * 17., b.w, 17.), text, t.fg, 12.);
                        }
                    } else if small && !v {
                        s.center(b, self.time.clock(self.config.seconds), t.fg, 12.)
                    } else {
                        let pair = b.center(b.w, 34.);
                        s.center(
                            pair.at(0., 0., b.w, 17.),
                            self.time.clock(self.config.seconds),
                            t.fg,
                            if v { 11. } else { 12. },
                        );
                        let date = if v && b.w < 80. {
                            format!("{:02}/{:02}", self.time.month, self.time.day)
                        } else {
                            self.time.date()
                        };
                        s.center(pair.at(0., 17., b.w, 17.), date, t.fg, 12.);
                    }
                }
                Desktop => s.fill(
                    if v {
                        b.at(0., 0., b.w, 1.)
                    } else {
                        b.at(0., 0., 1., b.h)
                    },
                    if self.config.light {
                        0x999999
                    } else {
                        0x737373
                    },
                ),
                Overflow => s.center(b, "»", t.fg, 20.),
                Settings => {
                    let active = self.settings_task == Some(true);
                    if active {
                        s.fill(b, if over { t.active } else { t.hover });
                    }
                    let size = if small { 18. } else { 24. };
                    let mut icon = b.center(size, size);
                    if self.config.labels && (!v || b.w >= 104.) {
                        icon.x = b.x + 10.;
                        s.text(
                            b.at(size + 19., 0., b.w - size - 23., b.h),
                            "設定",
                            t.fg,
                            12.,
                        );
                    }
                    if pressed {
                        icon = icon.inset(1.);
                    }
                    s.fill(icon, BLUE);
                    s.glyph("settings", icon.inset(3.), WHITE);
                    s.fill(task_line(self.config.edge, b, active || hovered), t.accent);
                }
                App(i) => {
                    let a = self.apps[i].clone();
                    let active = a.running()
                        && self
                            .running
                            .iter()
                            .any(|p| p.path == a.path && self.active == p.pid && !p.hidden);
                    let stacked = self.stacked(&a);
                    if active {
                        s.fill(b, if over { t.active } else { t.hover })
                    }
                    if stacked {
                        // A second pane is visible behind the leading task button.
                        let gap = if hovered { 6. } else { 4. };
                        let edge = b.at(b.w - gap - 1., 0., 1., b.h);
                        s.fill(edge, t.bg);
                        s.fill(
                            b.at(b.w - gap, 2., gap - 1., b.h - 2.),
                            if hovered { t.active } else { t.line },
                        );
                    }
                    let sz = if small { 22. } else { 30. };
                    let mut icon = b.center(sz, sz);
                    if stacked {
                        icon.x -= 2.;
                    }
                    if self.config.labels && (!v || b.w >= 104.) {
                        icon.x = b.x + 7.;
                        s.text(b.at(sz + 13., 0., b.w - sz - 17., b.h), &a.name, t.fg, 12.);
                    }
                    if pressed {
                        icon = icon.inset(2.)
                    }
                    s.image(icon, self.icon(&a.path));
                    if a.running() {
                        let line = task_line(self.config.edge, b, active || hovered);
                        s.fill(line, t.accent);
                        if stacked && !v {
                            let gap = if hovered { 6. } else { 4. };
                            s.fill(b.at(b.w - gap - 1., line.y - b.y, 1., 3.), t.bg);
                            s.fill(b.at(b.w - gap, line.y - b.y, gap - 1., 3.), t.accent);
                        }
                    }
                    if self.indicator_mark().is_none()
                        && self.drag.as_ref().is_some_and(|(_, to)| *to == i)
                    {
                        s.fill(
                            if v {
                                b.at(0., 0., b.w, 3.)
                            } else {
                                b.at(0., 0., 3., b.h)
                            },
                            t.accent,
                        );
                    }
                }
            }
            if self.indicator_mark() == Some(item) {
                s.border(b.inset(1.), t.accent, 2.);
            }
            if self.fly == Fly::Navigate && self.anchor == Some(item) {
                s.border(b.inset(1.), t.fg, 1.);
            }
        }
        if let Some(b) = tenbar::layout::grip(&self.config, frame) {
            let line = match self.config.edge {
                Edge::Left => b.at(b.w - 1., 0., 1., b.h),
                Edge::Right => b.at(0., 0., 1., b.h),
                Edge::Top => b.at(0., b.h - 1., b.w, 1.),
                Edge::Bottom => b.at(0., 0., b.w, 1.),
            };
            s.fill(line, t.line);
        }
        s
    }
    #[cfg(debug_assertions)]
    pub fn guide_scene(&mut self) -> Scene {
        let mut s = self.bar_scene();
        let width = self.bar.frame.w;
        let blue = 0x006aba;
        s.fill(r(0., 40., width, 142.), 0xf3f7fc);
        for (x, start, heading, first, second) in [
            (
                24.,
                24.,
                "スタート",
                "⊞  または  ⌘ を単押し",
                "Ctrl ＋ Esc でも開閉",
            ),
            (
                409.,
                371.,
                "アプリ",
                "カーソルを合わせてプレビュー",
                "右クリックでピン留め・終了",
            ),
            (
                width - 30.,
                width - 278.,
                "アクション センター",
                "右端の吹き出しをクリック",
                "アクセス許可・操作ガイド",
            ),
        ] {
            s.border(r(x - 22., 0., 44., 40.), 0xf6c245, 2.);
            s.fill(r(x - 1., 40., 2., 24.), blue);
            s.fill(r(start.min(x) - 1., 62., (start - x).abs() + 2., 2.), blue);
            s.fill(r(start - 3., 60., 7., 7.), blue);
            s.heading(r(start, 75., 286., 30.), heading, blue, 20.);
            s.text(r(start, 109., 286., 27.), first, 0x12283f, 17.);
            s.text(r(start, 138., 286., 27.), second, 0x425872, 16.);
        }
        s
    }
    pub(crate) fn hit(&mut self, hit: Hit, b: Rect) -> bool {
        let on = self.hot.as_ref() == Some(&hit);
        self.hits.push((hit, b));
        on
    }
    pub fn draw_popup(&mut self) {
        if self.fly == Fly::None {
            return;
        }
        let mut s = Scene::default();
        let t = Theme::new(self.config.light);
        let (w, h) = (self.pop.frame.w, self.pop.frame.h);
        self.hits.clear();
        let full = r(0., 0., w, h);
        s.background(
            full,
            if self.config.light {
                0xedf2f5
            } else {
                0x22313b
            },
            0.82,
        );
        match self.fly {
            Fly::None => {}
            Fly::Tip => {
                s.fill(full, 0xffffee);
                s.border(full, 0x656565, 1.);
                s.center(full, &self.tip, 0x101010, 12.)
            }
            Fly::Start => self.start_scene(&mut s, &t, w, h),
            Fly::Search => self.search_scene(&mut s, &t, w, h),
            Fly::Calendar => self.calendar_scene(&mut s, &t, w, h),
            Fly::Preview => self.preview_scene(&mut s, &t, w, h),
            Fly::Actions => self.actions_scene(&mut s, &t, w, h),
            Fly::Network => self.wifi_scene(&mut s, &t, w, h),
            Fly::Battery => self.battery_scene(&mut s, &t, w, h),
            Fly::Control => self.control_scene(&mut s, &t, w, h),
            Fly::Sound => self.sound_scene(&mut s, &t, w),
            Fly::Jump => self.menu_scene(&mut s, &t),
            Fly::Tray => self.indicator_panel(&mut s, &t),
            Fly::View => self.view_scene(&mut s, &t, w, h),
            Fly::Navigate => return,
            Fly::Overflow => {
                s.heading(r(18., 5., w - 36., 38.), "その他のアプリ", t.fg, 15.);
                self.list_scene(&mut s, &t, r(8., 44., w - 16., 42.));
                self.pager(&mut s, &t, w, h, self.results.len());
            }
        }
        if let Some(focus) = &self.panel_focus
            && let Some((_, area)) = self.hits.iter().find(|(t, _)| t == focus)
        {
            s.border(area.inset(1.), t.fg, 1.);
        }
        self.pop.update(s)
    }
    fn pager(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64, n: usize) {
        let rows = self.rows();
        if n <= rows {
            return;
        }
        s.center(
            r(0., h - 30., w, 30.),
            format!(
                "{} – {}  /  {}",
                self.offset + 1,
                (self.offset + rows).min(n),
                n
            ),
            t.hint,
            11.,
        );
        for (x, dir, glyph) in [(8., -1, "tray"), (w - 52., 1, "down")] {
            let a = r(x, h - 30., 44., 28.);
            let enabled = self.fly != Fly::Preview
                || if dir < 0 {
                    self.offset > 0
                } else {
                    self.offset + rows < n
                };
            if enabled && self.hit(Hit::Page(dir), a) {
                s.fill(a, t.hover)
            }
            s.glyph(
                glyph,
                a.center(14., 14.),
                if enabled { t.fg } else { t.line },
            )
        }
    }
    fn list_scene(&mut self, s: &mut Scene, t: &Theme, row: Rect) {
        let n = self.rows();
        for j in 0..n {
            let i = self.offset + j;
            let Some(app) = self.results.get(i).cloned() else {
                break;
            };
            let b = row.at(0., j as f64 * row.h, row.w, row.h);
            let over = self.hit(Hit::Launch(app.path.clone()), b);
            let selected = self.selected == i;
            if over || selected {
                s.fill(b, if selected { BLUE } else { t.hover })
            }
            let x = b.x + 6.;
            let y = b.y + (b.h - 30.) / 2.;
            s.fill(r(x, y, 30., 30.), if selected { 0x1b8ae0 } else { t.line });
            s.image(r(x + 1., y + 1., 28., 28.), self.icon(&app.path));
            s.text(
                b.at(46., 0., b.w - 54., b.h),
                app.name,
                if selected { WHITE } else { t.fg },
                13.,
            );
        }
        if self.results.is_empty() {
            s.text(row.inset(6.), "該当するアプリはありません", t.hint, 13.)
        }
    }
    fn view_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        let (cols, rows) = tenbar::layout::view_grid(w, h, self.cards.len());
        let width = ((w - 64.) / cols as f64).floor().min(410.);
        let height = ((h - 136.) / rows as f64).floor().min(260.);
        let x = ((w - cols as f64 * width) / 2.).floor();
        let y = 82. + ((h - 136. - height * rows as f64) / 2.).floor();
        let body = if self.config.light {
            0xe8eef1
        } else {
            0x1e2b34
        };
        s.background(r(0., 0., w, h), body, 0.58);
        s.heading(r(36., 15., 320., 48.), "タスク ビュー", t.fg, 21.);
        let desktop = if w < 490. {
            r(w - 112., 18., 40., 40.)
        } else {
            r(w - 254., 18., 186., 40.)
        };
        if self.hit(Hit::Desktop, desktop) {
            s.fill(desktop, t.hover)
        }
        s.glyph("network", desktop.at(10., 10., 20., 20.), t.fg);
        if w >= 490. {
            s.text(
                desktop.at(40., 0., 145., 40.),
                "デスクトップの表示",
                t.fg,
                14.,
            );
        }
        let leave = r(w - 62., 18., 40., 40.);
        if self.hit(Hit::Dismiss, leave) {
            s.fill(leave, t.hover)
        }
        s.glyph("close", leave.center(19., 19.), t.fg);
        if self.cards.is_empty() {
            s.center(
                r(0., h / 2. - 25., w, 50.),
                "開いているウィンドウがありません",
                t.hint,
                17.,
            );
        }
        for i in 0..self.card_count() {
            let index = self.offset + i;
            let b = r(
                x + (i % cols) as f64 * width,
                y + (i / cols) as f64 * height,
                width,
                height,
            )
            .inset(8.);
            self.window_card(s, t, index, b);
        }
        self.pager(s, t, w, h, self.cards.len());
    }
    fn preview_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        let strip = self.preview_layout();
        s.background(r(0., 0., w, h), t.panel, 0.9);
        for index in strip.page(self.offset) {
            self.window_card(s, t, index, strip.cells[index]);
        }
        self.pager(s, t, w, h, self.cards.len());
    }
    fn window_card(&mut self, s: &mut Scene, t: &Theme, index: usize, b: Rect) {
        use tenbar::layout::preview;

        let Some(c) = self.cards.get(index).cloned() else {
            return;
        };
        let over = self.hit(Hit::Card(index), b);
        let close = preview::close(b);
        let can_close = c
            .window
            .as_ref()
            .is_some_and(|w| self.demo || w.ax.is_some());
        let closing = can_close && self.hit(Hit::Close(index), close);
        if over || closing {
            s.fill(b, t.hover)
        }
        if (self.fly == Fly::View || self.pop.key()) && self.selected == index && self.hot.is_none()
        {
            s.border(b, t.accent, 1.);
        }
        let title = c
            .window
            .as_ref()
            .map(|w| w.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&c.app.name);
        s.image(b.at(6., 5., 20., 20.), self.icon(&c.app.path));
        let show_close = can_close && (over || closing);
        let title_width = b.w - 37. - if show_close { close.w } else { 0. };
        s.text(b.at(31., 0., title_width, 30.), title, t.fg, 12.);
        if show_close {
            if closing {
                s.fill(close, 0xe81123)
            }
            s.glyph(
                "close",
                close.center(14., 14.),
                if closing { WHITE } else { t.fg },
            );
        }
        let body = preview::body(b);
        // Keep the normal click target everywhere except the explicit
        // setup link. A hover alone must never trigger a permission sheet.
        let setup = !self.capture
            && self.config.previews
            && !c.app.hidden
            && body.h >= 56.
            && !c
                .window
                .as_ref()
                .is_some_and(|w| w.minimized || self.images.contains_key(&w.id));
        let hint =
            !setup && over && !self.demo && !can_close && c.window.is_some() && body.h >= 95.;
        if let Some(win) = &c.window
            && let Some(img) = self.images.get(&win.id)
        {
            s.image(preview::fit(win.frame, body), img.clone());
        } else {
            s.fill(body, t.bg);
            let label = if c.window.as_ref().is_some_and(|w| w.minimized) {
                "最小化中"
            } else if c.app.hidden {
                "非表示"
            } else if !self.config.previews {
                "プレビューはオフ"
            } else if !self.capture {
                "画面収録はオフ"
            } else if c.window.is_none() {
                "ウィンドウなし"
            } else if c.window.as_ref().is_some_and(|w| self.awaiting_image(w.id)) {
                "読み込み中"
            } else {
                "画像を取得できません"
            };
            let footer = if setup {
                25.
            } else if hint {
                22.
            } else {
                0.
            };
            let area = body.at(0., 0., body.w, body.h - footer);
            let size = (area.h - 32.).min(area.w - 8.).clamp(0., 68.);
            let content = area.center(area.w, size + 26.);
            if size > 0. {
                s.image(
                    content.at((content.w - size) / 2., 0., size, size),
                    self.icon(&c.app.path),
                );
            }
            s.center(
                content.at(3., size, content.w - 6., 26.),
                label,
                t.hint,
                if content.w < 130. { 10. } else { 12. },
            );
        }
        if setup {
            let link = body.at(0., body.h - 25., body.w, 25.);
            let hot = self.hit(Hit::PreviewSetup(index), link);
            s.fill(link, if hot { t.accent } else { t.active });
            let ink = if hot {
                WHITE
            } else if self.config.light {
                t.accent
            } else {
                0x82dcff
            };
            s.center(link, "許可の設定へ　›", ink, 11.);
        } else if hint {
            let strip = body.at(0., body.h - 22., body.w, 22.);
            s.fill(strip, t.bg);
            s.center(strip, "アプリ単位で切り替え", t.hint, 11.);
        }
    }
    fn calendar_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        use calendar::Level;
        let cal = self.calendar;
        let now = self.time;
        let (year, month) = now.month(cal.offset);
        let compact = h < 356.;
        let trim = if compact { 65. } else { 0. };
        if compact {
            s.text(r(12., 4., 92., 32.), now.clock(true), t.fg, 18.);
        } else {
            s.text(r(22., 11., w - 32., 56.), now.clock(true), t.fg, 39.);
        }
        let date = if compact {
            r(112., 5., w - 120., 30.)
        } else {
            r(24., 64., w - 40., 25.)
        };
        let hot = self.hit(Hit::Today, date);
        s.text(
            date,
            format!("{}年{}月{}日", now.year, now.month, now.day),
            if hot { t.fg } else { t.accent },
            14.,
        );
        s.fill(r(0., 108. - trim, w, 1.), t.line);
        let start = year.div_euclid(10) * 10;
        let label = match cal.level {
            Level::Days => format!("{year}年{month}月"),
            Level::Months => format!("{year}年"),
            Level::Years => format!("{start}年 － {}年", start + 9),
        };
        let head = r(20., 115. - trim, w - 148., 39.);
        let hot = cal.level != Level::Years && self.hit(Hit::ZoomOut, head);
        s.text(
            head.at(4., 0., head.w - 4., head.h),
            label,
            if hot { t.accent } else { t.fg },
            15.,
        );
        for (x, n, g) in [(w - 108., -1, "tray"), (w - 60., 1, "down")] {
            let b = r(x, 115. - trim, 48., 39.);
            if self.hit(Hit::Month(n), b) {
                s.fill(b, t.hover)
            }
            s.glyph(g, b.center(19., 19.), t.fg)
        }
        let step = ((w - 24.) / 7.).floor();
        if cal.level == Level::Days {
            for (i, c) in "日月火水木金土".chars().enumerate() {
                s.center(
                    r(12. + i as f64 * step, 156. - trim, step, 34.),
                    c.to_string(),
                    t.hint,
                    13.,
                );
            }
            let dy = ((h - 190. + trim - 6.) / 6.).floor().clamp(1., 42.);
            for i in 0..42 {
                let (y, m, d) = cal.day_at(now, i);
                let b = r(
                    12. + (i % 7) as f64 * step,
                    190. - trim + (i / 7) as f64 * dy,
                    step,
                    dy,
                );
                let today = (y, m, d) == (now.year, now.month, now.day);
                let selected = cal.selection.unwrap_or((now.year, now.month, now.day)) == (y, m, d);
                let over = self.hit(Hit::PickDate(y, m, d), b);
                if today {
                    s.fill(b.inset(1.), BLUE);
                }
                if selected {
                    s.border(b.inset(1.), if today { BLUE } else { t.accent }, 2.);
                    if today {
                        s.border(b.inset(3.), t.panel, 1.);
                    }
                } else if over {
                    s.border(b.inset(1.), t.hint, 2.);
                }
                let fg = if today {
                    WHITE
                } else if m != month {
                    if self.config.light {
                        0x858585
                    } else {
                        0x92a2aa
                    }
                } else {
                    t.fg
                };
                s.center(b, d.to_string(), fg, 14.);
            }
        } else {
            let wide = (w - 24.) / 4.;
            let dy = ((h - 162. + trim - 6.) / 3.).floor().clamp(1., 91.);
            for i in 0..12 {
                let b = r(
                    12. + (i % 4) as f64 * wide,
                    162. - trim + (i / 4) as f64 * dy,
                    wide,
                    dy,
                );
                let (y, m, title) = if cal.level == Level::Months {
                    (year, i + 1, format!("{}月", i + 1))
                } else {
                    (start + i - 1, month, format!("{}年", start + i - 1))
                };
                let hot = self.hit(Hit::PickDate(y, m, 1), b);
                let current = y == now.year && (cal.level == Level::Years || m == now.month);
                if current {
                    s.fill(b.inset(2.), BLUE);
                }
                if hot {
                    s.border(b.inset(2.), t.hint, 2.);
                }
                s.center(
                    b,
                    title,
                    if current {
                        WHITE
                    } else if cal.level == Level::Years && (i == 0 || i == 11) {
                        t.hint
                    } else {
                        t.fg
                    },
                    15.,
                );
            }
        }
    }
    fn actions_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        let light = self.config.light;
        let tile = if light { 0xe1e6eb } else { 0x44515a };
        let section = if light { 0xfafcfe } else { 0x2e3b44 };
        s.background(
            r(0., 0., w, h),
            if light { 0xeff3f7 } else { 0x222e36 },
            0.68,
        );
        for (x, label, hit) in [
            (14., "通知の管理", Hit::Url(menu::NOTIFY_URL)),
            (w - 120., "操作ガイド  ↗", Hit::Help),
        ] {
            let b = r(x, 7., 106., 34.);
            let hot = self.hit(hit, b);
            s.center(b, label, if hot { t.fg } else { t.accent }, 13.);
        }
        let small = h < 335.;
        let first = if small { 44. } else { 93. };
        if !small {
            s.glyph("start", r(21., 59., 17., 17.), t.fg);
            s.heading(r(49., 49., 170., 37.), "TenBar", t.fg, 16.);
            s.text(
                r(w - 89., 49., 68., 37.),
                format!("v{}", env!("CARGO_PKG_VERSION")),
                t.hint,
                12.,
            );
        }
        let expanded = self.config.quick_expanded && h >= 574.;
        let ty = h - if expanded { 216. } else { 80. };
        let row_height = ((ty - first - 40.) / 4.).clamp(17., 64.).floor();
        for (i, (name, sub, on, glyph, action)) in [
            (
                "Windows キー",
                if self.config.win_key == tenbar::model::WinKey::Off {
                    "単押しを設定する"
                } else {
                    "⌘ 単押しでスタート"
                },
                self.have_keys,
                "start",
                if self.config.win_key == tenbar::model::WinKey::Off {
                    Hit::Preferences(crate::preferences::Page::Keys)
                } else {
                    Hit::Input
                },
            ),
            (
                "アクセシビリティ",
                "窓の操作・メニューバーとの連携",
                self.ax,
                "view",
                Hit::Access,
            ),
            (
                "画面収録",
                "ウィンドウのプレビュー",
                self.capture,
                "picture",
                Hit::Capture,
            ),
            (
                "ログイン時に起動",
                "この Mac で自動起動",
                self.login == 1,
                "power",
                Hit::Login,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let b = r(16., first + i as f64 * row_height, w - 32., row_height - 1.);
            let hot = self.hit(action, b);
            s.fill(b, if hot { tile } else { section });
            s.glyph(
                glyph,
                b.at(0., 0., 46., b.h).center(17., 17.),
                if on { t.accent } else { t.fg },
            );
            let double = row_height >= 48.;
            s.text(
                b.at(47., 0., b.w - 149., if double { b.h - 18. } else { b.h }),
                name,
                t.fg,
                14.,
            );
            if double {
                s.text(
                    b.at(47., b.h / 2., b.w - 142., b.h / 2. - 4.),
                    sub,
                    t.hint,
                    12.,
                );
            }
            let state = if on {
                "オン"
            } else if i == 3 && self.login == 2 {
                "承認待ち"
            } else if i == 3 || (i == 0 && self.config.win_key == tenbar::model::WinKey::Off) {
                "オフ"
            } else {
                "未許可"
            };
            s.center(
                b.at(b.w - 91., 0., 62., b.h),
                state,
                if on { t.accent } else { t.hint },
                12.,
            );
            s.glyph(
                "right",
                b.at(b.w - 28., 0., 25., b.h).center(12., 12.),
                t.hint,
            );
        }
        if h >= 574. {
            let expand = r(16., ty - 37., 132., 34.);
            let hot = self.hit(Hit::Toggle(OptionKey::Expand), expand);
            s.text(
                expand,
                if expanded {
                    "折りたたむ"
                } else {
                    "展開"
                },
                if hot { t.fg } else { t.accent },
                13.,
            );
        }
        let settings = r(w - 139., ty - 37., 124., 34.);
        let hot = self.hit(Hit::Settings, settings);
        s.center(
            settings,
            "タスク バーの設定",
            if hot { t.fg } else { t.accent },
            13.,
        );
        let actions = [
            (
                "自動非表示",
                "down",
                self.config.auto_hide,
                Hit::Toggle(OptionKey::Auto),
            ),
            (
                "プレビュー",
                "view",
                self.config.previews,
                Hit::Toggle(OptionKey::Previews),
            ),
            ("コントロール", "settings", false, Hit::Panel(Fly::Control)),
            (
                "すべての設定",
                "settings",
                false,
                Hit::Preferences(crate::preferences::Page::Home),
            ),
            (
                "小さいボタン",
                "minimize",
                self.config.small,
                Hit::Toggle(OptionKey::Small),
            ),
            ("ライトテーマ", "sun", light, Hit::Toggle(OptionKey::Light)),
            (
                "透明効果",
                "picture",
                self.config.transparent,
                Hit::Toggle(OptionKey::Transparent),
            ),
            ("Bluetooth", "bluetooth", false, Hit::Url(menu::BT_URL)),
            (
                "固定",
                "pin",
                self.config.locked,
                Hit::Toggle(OptionKey::Lock),
            ),
            ("サウンド", "sound", false, Hit::Panel(Fly::Sound)),
            ("ガイド", "document", false, Hit::Help),
            ("終了", "power", false, Hit::Quit),
        ];
        let step = ((w - 28.) / 4.).floor();
        for (i, (label, glyph, on, hit)) in actions
            .into_iter()
            .take(if expanded { 12 } else { 4 })
            .enumerate()
        {
            let b = r(
                16. + (i % 4) as f64 * step,
                ty + (i / 4) as f64 * 68.,
                step - 4.,
                64.,
            );
            let over = self.hit(hit, b);
            s.fill(b, if on { BLUE } else { tile });
            if over {
                s.border(b, t.hint, 1.);
            }
            let fg = if on { WHITE } else { t.fg };
            s.glyph(glyph, b.at(8., 8., 17., 17.), fg);
            s.text(b.at(6., 36., b.w - 10., 25.), label, fg, 12.);
        }
    }
}
