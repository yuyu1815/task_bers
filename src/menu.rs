use crate::{
    keys, mac,
    panel::OptionRow as Row,
    ui::{Bar, Fly, Hit, OptionKey},
    windows::{self, Window},
};
use tenbar::{
    layout::Item,
    model::{App, Edge, Search, WinKey, toggle},
};

pub const SOUND_URL: &str = "x-apple.systempreferences:com.apple.Sound-Settings.extension";
pub const WIFI_URL: &str = "x-apple.systempreferences:com.apple.wifi-settings-extension";
pub const BT_URL: &str = "x-apple.systempreferences:com.apple.BluetoothSettings";
pub const NOTIFY_URL: &str = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
pub const ACCOUNT_URL: &str = "x-apple.systempreferences:com.apple.Users-Groups-Settings.extension";
pub const SYSTEM_URL: &str = "x-apple.systempreferences:";
pub const INPUT_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";

#[derive(Clone)]
pub enum Command {
    None,
    Action(Hit),
    Edge(Edge),
    Display(u32),
    Win(WinKey),
    Search(Search),
    Delay(u64),
    Pin(String, bool),
    New(String),
    Terminate(App, bool),
    Minimize(App),
    Window(windows::Ax, u8),
    HideOthers,
    Quick,
    Calendar,
    View,
    Sleep,
}
impl Bar {
    fn row(&mut self, name: impl Into<String>, command: Command, checked: bool) -> Row {
        self.menu_commands.push(command);
        Row::new(name, self.menu_commands.len() - 1, checked)
    }
    fn action_row(&mut self, name: impl Into<String>, action: Hit) -> Row {
        self.row(name, Command::Action(action), false)
    }
    fn prepare(&mut self) {
        self.dismiss();
        self.menu_commands = vec![Command::None];
    }
    fn show_menu(&self, rows: &[Row]) {
        let (x, y) = mac::mouse();
        let b = self.bar.frame;
        let point = if b.contains(x, y) {
            (x, y)
        } else if self.config.edge.vertical() {
            (b.x + b.w / 2., b.y + b.h - 30.)
        } else {
            (b.x + 28., b.y + b.h / 2.)
        };
        self.bar.menu(rows, point)
    }
    pub fn app_menu(&mut self, a: App, win: Option<Window>) {
        self.prepare();
        let anchor = self
            .apps
            .iter()
            .position(|item| item.path == a.path)
            .map(Item::App)
            .unwrap_or(Item::Start);
        self.jump_app = Some(a.clone());
        let path = &a.path;
        let pinned = self.config.pins.contains(path);
        let tile = self.config.tiles.contains(path);
        let mut rows = vec![
            self.action_row(format!("{} を開く", a.name), Hit::Launch(path.clone())),
            self.row(
                "新しいインスタンスを開く",
                Command::New(path.clone()),
                false,
            ),
            Row::sep(),
            self.row(
                if pinned {
                    "タスク バーからピン留めを外す"
                } else {
                    "タスク バーにピン留めする"
                },
                Command::Pin(path.clone(), false),
                false,
            ),
            self.row(
                if tile {
                    "スタートからピン留めを外す"
                } else {
                    "スタートにピン留めする"
                },
                Command::Pin(path.clone(), true),
                false,
            ),
        ];
        if a.running() {
            rows.push(Row::sep());
            let wins = if self.demo {
                vec![]
            } else if let Some(w) = win {
                vec![w]
            } else {
                windows::list(a.pid)
            };
            let mut groups = Vec::new();
            for (idx, w) in wins.into_iter().enumerate() {
                if let Some(ax) = w.ax {
                    let title = if w.title.is_empty() {
                        format!("ウィンドウ {}", idx + 1)
                    } else {
                        w.title.chars().take(46).collect()
                    };
                    let sub = vec![
                        self.row("手前に表示", Command::Window(ax.clone(), 0), false),
                        self.row(
                            if w.minimized {
                                "元に戻す"
                            } else {
                                "最小化"
                            },
                            Command::Window(ax.clone(), if w.minimized { 0 } else { 1 }),
                            false,
                        ),
                        self.row("拡大／縮小", Command::Window(ax.clone(), 2), false),
                        Row::sep(),
                        self.row("ウィンドウを閉じる", Command::Window(ax, 3), false),
                    ];
                    groups.push(Row::group(&title, sub));
                }
            }
            if groups.len() == 1 {
                let sub = groups.pop().unwrap().sub;
                rows.extend(sub.into_iter().skip(1).filter(|row| !row.name.is_empty()));
            } else if !groups.is_empty() {
                rows.push(Row::group("ウィンドウを選択", groups));
            }
            rows.push(self.row(
                if a.hidden {
                    "再表示"
                } else {
                    "アプリを隠す"
                },
                Command::Minimize(a.clone()),
                false,
            ));
            if mac::can_quit(&a) {
                rows.push(Row::sep());
                rows.push(self.row("アプリを終了", Command::Terminate(a.clone(), false), false));
                rows.push(self.row("強制終了…", Command::Terminate(a, true), false));
            }
        }
        self.jump = rows;
        self.open(Fly::Jump, anchor, true)
    }
    pub fn start_menu(&mut self) {
        self.prepare();
        let rows = vec![
            self.action_row("スタート    Ctrl + Esc", Hit::Start),
            self.row("タスク ビュー", Command::View, false),
            self.row("カレンダー", Command::Calendar, false),
            self.action_row("デスクトップを表示", Hit::Desktop),
            Row::sep(),
            self.action_row("システム設定", Hit::Url(SYSTEM_URL)),
            self.action_row("タスク バーの設定", Hit::Settings),
            self.row("クイック設定とアクセス許可", Command::Quick, false),
            Row::sep(),
            self.action_row("図で見る操作ガイド", Hit::Help),
            self.action_row("TenBar を終了", Hit::Quit),
        ];
        self.show_menu(&rows)
    }
    pub fn power_menu(&mut self) {
        let point = mac::mouse();
        self.prepare();
        let rows = vec![
            self.row("スリープ…", Command::Sleep, false),
            self.action_row(
                "ロック画面の設定",
                Hit::Url("x-apple.systempreferences:com.apple.Lock-Screen-Settings.extension"),
            ),
            Row::sep(),
            self.action_row("図で見る操作ガイド", Hit::Help),
            self.action_row("TenBar を終了", Hit::Quit),
        ];
        self.bar.menu(&rows, point);
    }
    pub fn settings_menu(&mut self) {
        use OptionKey::*;
        self.prepare();
        let c = self.config.clone();
        let edges = [
            ("下", Edge::Bottom),
            ("左", Edge::Left),
            ("上", Edge::Top),
            ("右", Edge::Right),
        ]
        .into_iter()
        .map(|(s, e)| self.row(s, Command::Edge(e), e == c.edge))
        .collect();
        let search = [
            ("検索ボックスを表示", Search::Box),
            ("検索アイコンを表示", Search::Icon),
            ("表示しない", Search::Off),
        ]
        .into_iter()
        .map(|(s, e)| self.row(s, Command::Search(e), e == c.search))
        .collect();
        let mut displays =
            vec![self.row("メインディスプレイ", Command::Display(0), c.display == 0)];
        for (id, title, _) in mac::screens() {
            displays.push(self.row(title, Command::Display(id), c.display == id))
        }
        let mut inputs = vec![Row::new(
            if self.have_keys {
                "単押し • 有効"
            } else {
                "単押し • 未接続"
            },
            0,
            false,
        )];
        inputs.extend(
            [
                ("左右の ⌘", WinKey::Both),
                ("左 ⌘", WinKey::Left),
                ("右 ⌘", WinKey::Right),
                ("単押しを使わない", WinKey::Off),
            ]
            .into_iter()
            .map(|(s, e)| self.row(s, Command::Win(e), c.win_key == e)),
        );
        inputs.push(Row::sep());
        inputs.push(self.row(
            "追加の ⌘ ショートカット",
            Command::Action(Hit::Toggle(Combos)),
            c.win_combos,
        ));
        inputs.push(Row::new("⌘ + 1〜0 / D / T / B / S / I / A", 0, false));
        if !self.failed_keys.is_empty() {
            inputs.push(Row::new(
                format!("競合あり • {} 件", self.failed_keys.len()),
                0,
                false,
            ))
        }
        inputs.push(self.action_row("入力監視を開く…", Hit::Input));
        let mut preview = vec![
            self.row(
                "ウィンドウのプレビュー",
                Command::Action(Hit::Toggle(Previews)),
                c.previews,
            ),
            self.row(
                "端に合わせてデスクトップを表示",
                Command::Action(Hit::Toggle(Peek)),
                c.peek,
            ),
            Row::sep(),
        ];
        for (s, n) in [("すぐに", 150), ("標準", 380), ("ゆっくり", 800)] {
            preview.push(self.row(s, Command::Delay(n), c.delay_ms == n))
        }
        let mut rows = vec![
            self.row("クイック設定とアクセス許可", Command::Quick, false),
            Row::sep(),
            Row::group("検索", search),
            Row::group("プレビュー", preview),
            Row::group("Windows キー", inputs),
            Row::group("画面上の位置", edges),
            Row::group("ディスプレイ", displays),
            Row::sep(),
        ];
        for (s, k, on) in [
            ("タスク ビュー ボタンを表示", View, c.show_view),
            ("アプリ名を表示", Labels, c.labels),
            ("小さいボタンを使う", Small, c.small),
            ("時計に秒を表示", Seconds, c.seconds),
            ("ライトテーマ", Light, c.light),
            ("タスク バーを自動的に隠す", Auto, c.auto_hide),
            ("フルスクリーン時は隠す", Fullscreen, c.hide_fullscreen),
            ("タスク バーを固定する", Lock, c.locked),
        ] {
            rows.push(self.row(s, Command::Action(Hit::Toggle(k)), on));
        }
        rows.extend([
            Row::sep(),
            self.action_row("デスクトップを表示", Hit::Desktop),
            self.row("ほかのアプリを隠す", Command::HideOthers, false),
            self.row(
                "ログイン時に起動",
                Command::Action(Hit::Login),
                mac::login_status() == 1,
            ),
            Row::sep(),
            self.action_row("図で見る操作ガイド", Hit::Help),
            self.action_row("TenBar を終了", Hit::Quit),
        ]);
        self.show_menu(&rows)
    }
    pub fn option(&mut self, k: OptionKey) {
        use OptionKey::*;
        let c = &mut self.config;
        let flag = match k {
            Small => &mut c.small,
            Auto => &mut c.auto_hide,
            Fullscreen => &mut c.hide_fullscreen,
            Light => &mut c.light,
            Previews => &mut c.previews,
            Peek => &mut c.peek,
            Labels => &mut c.labels,
            Seconds => &mut c.seconds,
            View => &mut c.show_view,
            Lock => &mut c.locked,
            Combos => &mut c.win_combos,
        };
        if k == Combos
            && !*flag
            && !mac::confirm(
                "追加のショートカットを有効にしますか？",
                "⌘ + 1〜0、D、T、B、S、I、A を TenBar が優先します。全選択・保存・タブ操作など、通常のアプリのショートカットと競合します。",
                "有効にする",
            )
        {
            return;
        }
        *flag = !*flag;
        if k == Combos {
            self.failed_keys = keys::register(*flag)
        }
        self.save();
    }
    pub fn command(&mut self, command: Command) {
        use Command::*;
        match command {
            None => return,
            Edge(e) => self.config.edge = e,
            Display(id) => self.config.display = id,
            Win(w) => {
                self.config.win_key = w;
                self.have_keys = keys::listen(w)
            }
            Delay(n) => self.config.delay_ms = n,
            Search(s) => self.config.search = s,
            Pin(path, tile) => toggle(
                if tile {
                    &mut self.config.tiles
                } else {
                    &mut self.config.pins
                },
                &path,
            ),
            Action(hit) => return self.action(hit, false),
            New(path) => return self.action(Hit::Launch(path), true),
            Terminate(app, force) => {
                if !mac::quit(&app, force) && !force {
                    self.message("終了できませんでした")
                }
                return;
            }
            Minimize(a) => {
                if a.hidden {
                    mac::activate(&a);
                } else {
                    mac::hide(&a);
                }
                return;
            }
            Window(ax, action) => {
                let ok = match action {
                    0 => ax.raise(),
                    1 => ax.minimize(true),
                    2 => ax.zoom(),
                    _ => ax.close(),
                };
                if !ok {
                    self.message("このウィンドウでは操作できませんでした")
                }
                return;
            }
            HideOthers => {
                for app in mac::running() {
                    if app.pid != self.active && mac::can_quit(&app) {
                        mac::hide(&app);
                    }
                }
                return;
            }
            Quick => return self.switch(Fly::Actions, Item::Actions),
            Calendar => return self.switch(Fly::Calendar, Item::Clock),
            View => return self.switch(Fly::View, Item::View),
            Sleep => {
                if mac::confirm(
                    "Mac をスリープしますか？",
                    "作業中のアプリはそのまま残ります。",
                    "スリープ",
                ) {
                    let _ = std::process::Command::new("/usr/bin/pmset")
                        .arg("sleepnow")
                        .status();
                }
                return;
            }
        }
        self.save();
    }
}
