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

impl Bar {
    pub fn draw_bar(&mut self) {
        let scene = self.bar_scene();
        self.bar.update(scene);
    }
    fn bar_scene(&mut self) -> Scene {
        use Item::*;
        let mut s = Scene::default();
        let t = Theme::new(self.config.light);
        let v = self.config.edge.vertical();
        let frame = self.bar.frame;
        let full = r(0., 0., frame.w, frame.h);
        s.fill(full, t.bg);
        if self.hidden {
            return s;
        }
        let small = self.config.small;
        for (item, b) in self.cells.clone() {
            let over = self.hover == Some(item);
            let pressed = self.down.is_some_and(|(i, _, _)| item == i);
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
                    b.center(18., 18.),
                    if hovered { 0x29a5f6 } else { t.fg },
                ),
                Search if b.w >= 130. => {
                    s.fill(b, WHITE);
                    if hovered {
                        s.border(b, if open { BLUE } else { 0x9c9c9c }, 2.)
                    }
                    s.glyph("search", b.at(13., 11., 18., 18.), 0x232323);
                    if self.demo || self.fly != Fly::Search || self.query.is_empty() {
                        s.text(
                            b.at(43., 0., b.w - 48., b.h),
                            if self.fly == Fly::Search && !self.query.is_empty() {
                                &self.query
                            } else {
                                "ここに入力して検索"
                            },
                            0x474747,
                            14.,
                        );
                    }
                }
                Search => s.glyph("search", b.center(18., 18.), t.fg),
                View => s.glyph("view", b.center(21., 21.), t.fg),
                Tray => s.glyph("tray", b.center(16., 16.), t.fg),
                Sound => s.glyph("sound", b.center(17., 17.), t.fg),
                Actions => s.glyph("actions", b.center(18., 18.), t.fg),
                Clock => {
                    if small && !v {
                        s.center(b, self.time.clock(self.config.seconds), t.fg, 12.)
                    } else {
                        let pair = b.center(b.w, 34.);
                        s.center(
                            pair.at(0., 0., b.w, 17.),
                            self.time.clock(self.config.seconds),
                            t.fg,
                            if v { 11. } else { 12. },
                        );
                        let date = if v {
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
                    if self.config.labels && !v {
                        icon.x = b.x + 7.;
                        s.text(b.at(sz + 13., 0., b.w - sz - 17., b.h), &a.name, t.fg, 12.);
                    }
                    if pressed {
                        icon = icon.inset(2.)
                    }
                    s.image(icon, self.icon(&a.path));
                    if a.running() {
                        let pad = if active || hovered { 0. } else { 3. };
                        let line = match self.config.edge {
                            Edge::Left => b.at(0., pad, 3., b.h - 2. * pad),
                            Edge::Right => b.at(b.w - 3., pad, 3., b.h - 2. * pad),
                            Edge::Top => b.at(pad, 0., b.w - 2. * pad, 3.),
                            Edge::Bottom => b.at(pad, b.h - 3., b.w - 2. * pad, 3.),
                        };
                        s.fill(line, t.accent);
                        if stacked && !v {
                            let gap = if hovered { 6. } else { 4. };
                            s.fill(b.at(b.w - gap - 1., line.y - b.y, 1., 3.), t.bg);
                            s.fill(b.at(b.w - gap, line.y - b.y, gap - 1., 3.), t.accent);
                        }
                    }
                    if self.drag.as_ref().is_some_and(|(_, to)| *to == i) {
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
        }
        s
    }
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
                405.,
                371.,
                "アプリ",
                "カーソルを合わせてプレビュー",
                "右クリックでピン留め・終了",
            ),
            (
                width - 30.,
                width - 278.,
                "クイック設定",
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
        s.fill(full, t.panel);
        match self.fly {
            Fly::None => {}
            Fly::Tip => {
                s.fill(full, 0xffffee);
                s.border(full, 0x656565, 1.);
                s.center(full, &self.tip, 0x101010, 12.)
            }
            Fly::Start => self.start_scene(&mut s, &t, w, h),
            Fly::Search => self.search_scene(&mut s, &t, w, h),
            Fly::Calendar => self.calendar_scene(&mut s, &t, w),
            Fly::Preview => self.preview_scene(&mut s, &t, w, h),
            Fly::Actions => self.actions_scene(&mut s, &t, w, h),
            Fly::Sound => self.sound_scene(&mut s, &t, w),
            Fly::Jump => {
                let mut y = 6.;
                for index in 0..self.jump.len() {
                    let row = &self.jump[index];
                    if row.name.is_empty() {
                        s.fill(r(13., y + 4., w - 26., 1.), t.line);
                        y += 9.;
                        continue;
                    }
                    let name = row.name.clone();
                    let sub = !row.sub.is_empty();
                    let force = name == "強制終了…";
                    let quit = name == "アプリを終了";
                    let b = r(4., y, w - 8., 38.);
                    let hot = self.hit(Hit::Menu(index), b);
                    if hot {
                        s.fill(b, if force { 0xc42b1c } else { t.hover })
                    }
                    let fg = if force {
                        if hot {
                            WHITE
                        } else if self.config.light {
                            0xae1515
                        } else {
                            0xff9990
                        }
                    } else {
                        t.fg
                    };
                    if index == 0
                        && let Some(a) = self.jump_app.clone()
                    {
                        s.image(b.at(9., 6., 26., 26.), self.icon(&a.path))
                    } else if quit || force {
                        s.glyph(
                            if quit { "close" } else { "power" },
                            b.at(14., 11., 16., 16.),
                            fg,
                        )
                    } else if name.contains("ピン留め") {
                        s.glyph("pin", b.at(14., 11., 16., 16.), fg)
                    } else if index == 1 {
                        s.glyph("view", b.at(14., 11., 16., 16.), fg)
                    } else if sub {
                        s.glyph("right", b.at(b.w - 26., 12., 14., 14.), fg)
                    }
                    s.text(b.at(44., 0., b.w - 60., 38.), name, fg, 13.);
                    y += 38.;
                }
                s.border(full, t.line, 1.);
            }
            Fly::Tray => {
                s.heading(r(16., 6., 230., 36.), "システム トレイ", t.fg, 14.);
                for (i, (name, action)) in [
                    ("Wi-Fi", Hit::Url(menu::WIFI_URL)),
                    ("Bluetooth", Hit::Url(menu::BT_URL)),
                    ("サウンド", Hit::Url(menu::SOUND_URL)),
                    ("通知", Hit::Url(menu::NOTIFY_URL)),
                    ("システム設定", Hit::Url(menu::SYSTEM_URL)),
                    ("タスク バー", Hit::Settings),
                ]
                .into_iter()
                .enumerate()
                {
                    let b = r(
                        12. + (i % 3) as f64 * 84.,
                        46. + (i / 3) as f64 * 74.,
                        80.,
                        70.,
                    );
                    let over = self.hit(action, b);
                    s.fill(b, if over { t.active } else { t.hover });
                    if i == 2 || i == 3 || i == 4 || i == 5 {
                        s.glyph(
                            ["", "", "sound", "actions", "settings", "start"][i],
                            b.at(31., 12., 18., 18.),
                            t.fg,
                        );
                    } else {
                        s.center(
                            b.at(0., 3., 80., 34.),
                            if i == 0 { "◉" } else { "ᛒ" },
                            t.fg,
                            20.,
                        )
                    }
                    s.center(b.at(0., 34., 80., 32.), name, t.fg, 11.);
                }
            }
            Fly::View => self.view_scene(&mut s, &t, w, h),
            Fly::Overflow | Fly::Navigate => {
                s.heading(
                    r(18., 5., w - 36., 38.),
                    if self.fly == Fly::Overflow {
                        "その他のアプリ"
                    } else {
                        "タスク バー"
                    },
                    t.fg,
                    15.,
                );
                self.list_scene(&mut s, &t, r(8., 44., w - 16., 42.));
                self.pager(&mut s, &t, w, h, self.results.len());
            }
        }
        self.pop.update(s)
    }
    fn pager(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64, n: usize) {
        if n <= self.rows() {
            return;
        }
        s.center(
            r(0., h - 30., w, 30.),
            format!(
                "{} – {}  /  {}",
                self.offset + 1,
                (self.offset + self.rows()).min(n),
                n
            ),
            t.hint,
            11.,
        );
        for (x, dir, glyph) in [(8., -1, "tray"), (w - 52., 1, "down")] {
            let a = r(x, h - 30., 44., 28.);
            if self.hit(Hit::Page(dir), a) {
                s.fill(a, t.hover)
            }
            s.glyph(glyph, a.center(14., 14.), t.fg)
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
        s.fill(r(0., 0., w, h), body);
        s.heading(r(36., 15., 320., 48.), "タスク ビュー", t.fg, 21.);
        let desktop = r(w - 254., 18., 186., 40.);
        if self.hit(Hit::Desktop, desktop) {
            s.fill(desktop, t.hover)
        }
        s.glyph("network", desktop.at(10., 10., 20., 20.), t.fg);
        s.text(
            desktop.at(40., 0., 145., 40.),
            "デスクトップの表示",
            t.fg,
            14.,
        );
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
        let count = self.card_count();
        let step = (w - 8.) / count.max(1) as f64;
        for i in 0..count {
            let index = i + self.offset;
            let b = r(4. + i as f64 * step, 4., step, 170.);
            self.window_card(s, t, index, b);
        }
        self.pager(s, t, w, h, self.cards.len());
    }
    fn window_card(&mut self, s: &mut Scene, t: &Theme, index: usize, b: Rect) {
        let Some(c) = self.cards.get(index).cloned() else {
            return;
        };
        let over = self.hit(Hit::Card(index), b);
        let close = b.at(b.w - 33., 0., 33., 30.);
        let can_close = c.window.as_ref().is_some_and(|w| w.ax.is_some());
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
        s.text(b.at(31., 0., b.w - 68., 30.), title, t.fg, 12.);
        if can_close && (over || closing) {
            if closing {
                s.fill(close, 0xe81123)
            }
            s.glyph(
                "close",
                close.center(14., 14.),
                if closing { WHITE } else { t.fg },
            );
        }
        let body = b.at(6., 32., b.w - 12., b.h - 38.);
        s.fill(body, t.bg);
        if let Some(win) = &c.window
            && let Some(img) = self.images.get(&win.id)
        {
            let scale = (body.w / win.size.0).min(body.h / win.size.1);
            s.image(
                body.center(win.size.0 * scale, win.size.1 * scale),
                img.clone(),
            );
        } else {
            s.image(
                body.at((body.w - 68.) / 2., (body.h - 96.) / 2., 68., 68.),
                self.icon(&c.app.path),
            );
            let label = if c.window.as_ref().is_some_and(|w| w.minimized) {
                "最小化中"
            } else if !self.capture {
                "画面収録はオフ"
            } else {
                &c.app.name
            };
            s.center(
                body.at(6., (body.h + 50.) / 2., body.w - 12., 26.),
                label,
                t.hint,
                12.,
            );
        }
    }
    fn calendar_scene(&mut self, s: &mut Scene, t: &Theme, w: f64) {
        let (year, month) = self.time.month(self.month);
        s.text(r(22., 9., w - 32., 55.), self.time.clock(true), t.fg, 37.);
        let date = r(24., 62., w - 40., 25.);
        let hot = self.hit(Hit::Today, date);
        s.text(
            date,
            format!(
                "{}年{}月{}日",
                self.time.year, self.time.month, self.time.day
            ),
            if hot { t.fg } else { t.accent },
            13.,
        );
        s.fill(r(0., 102., w, 1.), t.line);
        s.heading(
            r(24., 111., 180., 38.),
            format!("{year}年{month}月"),
            t.fg,
            15.,
        );
        for (x, n, g) in [(w - 110., -1, "tray"), (w - 60., 1, "down")] {
            let b = r(x, 111., 40., 38.);
            if self.hit(Hit::Month(n), b) {
                s.fill(b, t.hover)
            }
            s.glyph(g, b.center(19., 19.), t.fg)
        }
        let step = ((w - 32.) / 7.).floor();
        for (i, c) in "日月火水木金土".chars().enumerate() {
            s.center(
                r(16. + i as f64 * step, 151., step, 32.),
                c.to_string(),
                t.hint,
                12.,
            )
        }
        let first = calendar::first(year, month);
        let last = calendar::days(year, month);
        let (py, pm) = self.time.month(self.month - 1);
        for i in 0..42 {
            let d = i - first + 1;
            let day = if d < 1 {
                calendar::days(py, pm) + d
            } else if d > last {
                d - last
            } else {
                d
            };
            let b = r(
                16. + (i % 7) as f64 * step,
                184. + (i / 7) as f64 * 39.,
                step,
                39.,
            );
            let today = d == self.time.day && self.month == 0;
            if today {
                s.fill(b.inset(1.), BLUE);
                s.border(b.inset(3.), t.panel, 1.)
            }
            s.center(
                b,
                day.to_string(),
                if today {
                    WHITE
                } else if d < 1 || d > last {
                    0x909090
                } else {
                    t.fg
                },
                14.,
            );
        }
    }
    fn actions_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        s.heading(r(18., 9., w - 32., 36.), "クイック設定", t.fg, 19.);
        s.text(
            r(18., 46., w - 32., 24.),
            "TenBar   •   Windows 10 スタイル",
            t.hint,
            12.,
        );
        let guide = r(w - 107., 12., 96., 34.);
        if self.hit(Hit::Help, guide) {
            s.fill(guide, t.hover)
        }
        s.center(guide, "操作ガイド  ↗", t.accent, 12.);
        for (i, (name, desc, on, action)) in [
            (
                "Windows キー",
                "⌘ 単押しでスタート",
                self.have_keys,
                Hit::Input,
            ),
            (
                "アクセシビリティ",
                "個別のウィンドウ操作",
                self.ax,
                Hit::Access,
            ),
            (
                "画面収録",
                "ウィンドウのサムネイル",
                self.capture,
                Hit::Capture,
            ),
            (
                "ログイン時に起動",
                "この Mac で自動起動",
                self.login == 1,
                Hit::Login,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let b = r(8., 80. + i as f64 * 59., w - 16., 58.);
            if self.hit(action, b) {
                s.fill(b, t.hover)
            }
            s.text(b.at(12., 4., w - 110., 25.), name, t.fg, 14.);
            s.text(b.at(12., 28., w - 110., 23.), desc, t.hint, 11.5);
            s.center(
                b.at(b.w - 86., 0., 62., 58.),
                if on {
                    "オン"
                } else if i == 3 && self.login == 2 {
                    "承認待ち"
                } else if i == 3 || (i == 0 && self.config.win_key == tenbar::model::WinKey::Off) {
                    "オフ"
                } else {
                    "未許可"
                },
                if on { t.accent } else { t.hint },
                12.,
            );
            s.glyph("right", b.at(b.w - 24., 22., 12., 12.), t.hint);
        }
        s.fill(r(16., 321., w - 32., 1.), t.line);
        for (i, (name, enabled, hit)) in [
            (
                "自動非表示",
                self.config.auto_hide,
                Hit::Toggle(OptionKey::Auto),
            ),
            (
                "小さいボタン",
                self.config.small,
                Hit::Toggle(OptionKey::Small),
            ),
            (
                "ライトテーマ",
                self.config.light,
                Hit::Toggle(OptionKey::Light),
            ),
            (
                "プレビュー",
                self.config.previews,
                Hit::Toggle(OptionKey::Previews),
            ),
            ("バーの設定", false, Hit::Settings),
            ("終了", false, Hit::Quit),
        ]
        .into_iter()
        .enumerate()
        {
            let step = ((w - 24.) / 3.).floor();
            let b = r(
                14. + (i % 3) as f64 * step,
                h - 146. + (i / 3) as f64 * 68.,
                step - 4.,
                64.,
            );
            let hot = self.hit(hit, b);
            s.fill(b, if enabled { BLUE } else { t.hover });
            if hot {
                s.border(b, t.hint, 1.)
            }
            let fg = if enabled { WHITE } else { t.fg };
            if i >= 4 {
                s.glyph(
                    if i == 4 { "settings" } else { "power" },
                    b.at(10., 10., 16., 16.),
                    fg,
                )
            } else {
                s.text(
                    b.at(10., 4., 80., 25.),
                    if enabled { "オン" } else { "オフ" },
                    fg,
                    11.,
                )
            }
            s.text(b.at(10., 32., b.w - 14., 28.), name, fg, 12.);
        }
    }
    fn sound_scene(&mut self, s: &mut Scene, t: &Theme, w: f64) {
        let head = r(10., 6., w - 20., 38.);
        if self.hit(Hit::Url(menu::SOUND_URL), head) {
            s.fill(head, t.hover)
        }
        s.text(head.at(10., 0., w - 56., 38.), "サウンド設定", t.fg, 14.);
        s.glyph("right", head.at(w - 52., 12., 14., 14.), t.hint);
        if let Some((value, mute)) = self.sound {
            let b = r(8., 55., 46., 46.);
            if self.hit(Hit::Mute, b) {
                s.fill(b, t.hover)
            }
            s.glyph("sound", b.center(22., 22.), t.fg);
            if mute {
                s.glyph("close", b.at(28., 13., 18., 18.), t.fg)
            }
            let track = r(62., 56., w - 124., 44.);
            self.hit(Hit::Volume, track);
            let px = track.w * value as f64;
            s.fill(track.at(0., 21., track.w, 3.), t.line);
            s.fill(track.at(0., 21., px, 3.), t.accent);
            s.fill(track.at(px - 4., 10., 8., 25.), t.accent);
            s.center(
                r(w - 56., 55., 50., 46.),
                format!("{:.0}", value * 100.),
                t.fg,
                18.,
            );
        } else {
            s.text(
                r(20., 50., w - 40., 50.),
                "音量は出力機器で調節してください",
                t.hint,
                13.,
            )
        }
    }
}
