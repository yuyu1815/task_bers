mod flyout;
use crate::{
    keys, mac,
    ui::{Bar, Fly, Hit, OptionKey},
    windows::{self, Window},
};
pub use flyout::Menu;
use flyout::Row;
use tenbar::{
    layout::Item,
    model::{App, Edge, Search, Shortcut, WinKey, toggle},
};

pub const SOUND_URL: &str = "x-apple.systempreferences:com.apple.Sound-Settings.extension";
pub const NET_URL: &str = "x-apple.systempreferences:com.apple.Network-Settings.extension";
pub const KEYBOARD_URL: &str = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";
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
    Language(String),
    Chord(Shortcut),
    Delay(u64),
    Pin(String, bool),
    New(String),
    Terminate(App, bool),
    Minimize(App),
    Window(windows::Ax, u8),
    Focus(App, windows::Ax),
    CloseWindows(Vec<windows::Ax>),
    MinimizeGroup(Vec<windows::Ax>, bool),
    Find,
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
    fn show_menu(&mut self, rows: Vec<Row>, anchor: Item, at: Option<(f64, f64)>) {
        self.menu.rows = rows;
        self.menu.point = at;
        self.open(Fly::Jump, anchor, true);
    }
    pub fn app_menu(&mut self, a: App, win: Option<Window>) {
        self.show_app_menu(a, win, false)
    }
    pub fn window_menu(&mut self, a: App) {
        self.show_app_menu(a, None, true)
    }
    fn show_app_menu(&mut self, a: App, win: Option<Window>, windows_only: bool) {
        let point = if matches!(
            self.fly,
            Fly::Start | Fly::Search | Fly::View | Fly::Preview | Fly::Overflow
        ) && !self.demo
            && self.pop.frame.contains(mac::mouse().0, mac::mouse().1)
        {
            Some(mac::mouse())
        } else {
            None
        };
        self.prepare();
        let anchor = self
            .apps
            .iter()
            .position(|p| p.path == a.path)
            .map(Item::App)
            .unwrap_or(Item::Start);
        self.menu.app_icon = Some(self.icon(&a.path));
        let path = &a.path;
        let pinned = self.config.pins.contains(path);
        let tile = self.config.tiles.contains(path);
        let mut rows = vec![];
        let whole_group = win.is_none() && !self.demo && a.running();
        let wins = if let Some(win) = win {
            vec![(a.clone(), win)]
        } else if whole_group {
            self.cards_for(&a)
                .into_iter()
                .filter_map(|c| c.window.map(|w| (c.app, w)))
                .collect()
        } else {
            vec![]
        };
        let windows: Vec<_> = wins.iter().filter_map(|(_, w)| w.ax.clone()).collect();
        let instances: Vec<_> = if whole_group {
            self.running
                .iter()
                .filter(|app| app.path == a.path && mac::can_quit(app))
                .cloned()
                .collect()
        } else {
            vec![]
        };
        if !windows_only && windows.len() > 1 {
            rows.push(Row::new("ウィンドウ", 0, false));
            for (i, (owner, w)) in wins
                .iter()
                .enumerate()
                .filter(|(_, (_, w))| w.ax.is_some())
                .take(5)
            {
                let label = if w.title.is_empty() {
                    format!("{}  –  {}", a.name, i + 1)
                } else {
                    w.title.clone()
                };
                rows.push(
                    self.row(
                        label,
                        Command::Focus(owner.clone(), w.ax.clone().unwrap()),
                        false,
                    )
                    .icon("app"),
                );
            }
            rows.push(Row::sep());
        }
        if !windows_only {
            rows.push(Row::new("タスク", 0, false));
            rows.push(
                self.row(
                    "新しいインスタンスを開く",
                    Command::New(path.clone()),
                    false,
                )
                .icon("view"),
            );
            rows.push(
                self.row(
                    if tile {
                        "スタートからピン留めを外す"
                    } else {
                        "スタートにピン留めする"
                    },
                    Command::Pin(path.clone(), true),
                    false,
                )
                .icon("pin"),
            );
        }
        if windows_only && windows.len() > 1 {
            let mut targets = vec![];
            for (i, (owner, w)) in wins.iter().enumerate() {
                if let Some(ax) = w.ax.clone() {
                    let title = if w.title.is_empty() {
                        format!("ウィンドウ {}", i + 1)
                    } else {
                        w.title.clone()
                    };
                    targets.push(
                        self.row(title, Command::Focus(owner.clone(), ax), false)
                            .icon("app"),
                    );
                }
            }
            rows.push(Row::group("ウィンドウを選択", targets));
            for (label, minimize) in [("すべて元に戻す", false), ("すべて最小化", true)]
            {
                rows.push(
                    self.row(
                        label,
                        Command::MinimizeGroup(windows.clone(), minimize),
                        false,
                    )
                    .icon(if minimize { "minimize" } else { "view" }),
                );
            }
        }
        if let Some(ax) = windows.first() {
            let minimized = wins
                .iter()
                .find(|(_, w)| w.ax.is_some())
                .is_some_and(|(_, w)| w.minimized);
            if windows.len() == 1 {
                rows.push(
                    self.row(
                        if minimized {
                            "元に戻す"
                        } else {
                            "最小化"
                        },
                        Command::Window(ax.clone(), if minimized { 0 } else { 1 }),
                        false,
                    )
                    .icon(if minimized { "view" } else { "minimize" }),
                );
                rows.push(
                    self.row("拡大／縮小", Command::Window(ax.clone(), 2), false)
                        .icon("maximize"),
                );
            }
        } else if windows_only && a.running() && !self.ax {
            rows.push(
                self.action_row("ウィンドウ操作を許可…", Hit::Access)
                    .icon("settings"),
            );
        }
        if a.running() {
            rows.push(
                self.row(
                    if a.hidden {
                        "再表示"
                    } else {
                        "アプリを隠す"
                    },
                    Command::Minimize(a.clone()),
                    false,
                )
                .icon("minimize"),
            );
            if mac::can_quit(&a) {
                rows.push(self.quit_row(&a, &instances, &wins, true));
            }
        }
        if !rows.is_empty() {
            rows.push(Row::sep())
        }
        rows.push(
            self.action_row(&a.name, Hit::Launch(path.clone()))
                .icon("app"),
        );
        if !windows_only {
            rows.push(
                self.row(
                    if pinned {
                        "タスク バーからピン留めを外す"
                    } else {
                        "タスク バーにピン留めする"
                    },
                    Command::Pin(path.clone(), false),
                    false,
                )
                .icon("pin"),
            );
        }
        if !windows.is_empty() {
            rows.push(
                self.row(
                    if windows.len() == 1 {
                        "ウィンドウを閉じる"
                    } else {
                        "すべてのウィンドウを閉じる"
                    },
                    Command::CloseWindows(windows),
                    false,
                )
                .icon("close"),
            )
        }
        if a.running() && mac::can_quit(&a) {
            rows.push(self.quit_row(&a, &instances, &wins, false));
        }
        self.show_menu(rows, anchor, point);
    }
    /// A closing action on a thumbnail stays tied to that instance.
    /// A grouped icon with different processes must let the user choose.
    fn quit_row(
        &mut self,
        app: &App,
        instances: &[App],
        wins: &[(App, Window)],
        force: bool,
    ) -> Row {
        let (label, icon) = if force {
            ("強制終了…", "force")
        } else {
            ("アプリを終了", "close")
        };
        if instances.len() < 2 {
            return self
                .row(label, Command::Terminate(app.clone(), force), false)
                .icon(icon);
        }
        let choices = instances
            .iter()
            .map(|target| {
                let title = wins
                    .iter()
                    .find(|(owner, w)| owner.pid == target.pid && !w.title.is_empty())
                    .map_or(target.name.as_str(), |(_, w)| w.title.as_str());
                self.row(
                    format!("{}  ·  {}", target.pid, title),
                    Command::Terminate(target.clone(), force),
                    false,
                )
                .icon(icon)
            })
            .collect();
        Row::group(label, choices).icon(icon)
    }
    #[cfg(debug_assertions)]
    pub(crate) fn check_group_commands(&mut self) {
        self.prepare();
        let first = self.apps[0].clone();
        let second = App {
            pid: first.pid + 55,
            ..first.clone()
        };
        let instances = [first.clone(), second.clone()];
        for force in [true, false] {
            let row = self.quit_row(&first, &instances, &[], force);
            assert_eq!(row.tag, 0);
            assert_eq!(row.sub.len(), 2);
            for (action, owner) in row.sub.iter().zip(&instances) {
                assert!(
                    matches!(&self.menu_commands[action.tag],Command::Terminate(target,f) if target==owner&& *f==force)
                );
            }
            let selected = self.quit_row(&second, &[], &[], force);
            assert!(
                matches!(&self.menu_commands[selected.tag],Command::Terminate(target,f) if target==&second && *f==force)
            );
        }
        let finder = App {
            path: "/System/Library/CoreServices/Finder.app".into(),
            ..first.clone()
        };
        assert!(!mac::can_quit(&finder));
        let this = App {
            pid: std::process::id() as i32,
            ..first
        };
        assert!(!mac::can_quit(&this));
    }
    pub fn network_menu(&mut self) {
        let close = self.fly == Fly::Jump && self.anchor == Some(Item::Network);
        self.prepare();
        if close {
            return;
        }
        let rows = vec![
            Row::new(self.network.description(), 0, false),
            self.action_row("Wi-Fi", Hit::Url(WIFI_URL)).icon("wifi"),
            self.action_row("ネットワーク設定", Hit::Url(NET_URL))
                .icon("network"),
        ];
        self.show_menu(rows, Item::Network, None)
    }
    pub fn input_menu(&mut self) {
        let close = self.fly == Fly::Jump && self.anchor == Some(Item::Language);
        self.prepare();
        if close {
            return;
        }
        let mut rows = vec![Row::new("入力ソース", 0, false)];
        for input in crate::status::Input::available() {
            let current = input.id == self.input.id;
            rows.push(self.row(input.name, Command::Language(input.id), current));
        }
        rows.push(Row::sep());
        rows.push(
            self.action_row("キーボード設定", Hit::Url(KEYBOARD_URL))
                .icon("settings"),
        );
        self.show_menu(rows, Item::Language, None)
    }
    pub fn start_menu(&mut self) {
        self.prepare();
        let rows = vec![
            self.action_row("スタート    Ctrl + Esc", Hit::Start)
                .icon("start"),
            self.row("検索", Command::Find, false).icon("search"),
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
        self.show_menu(rows, Item::Start, None)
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
        self.show_menu(rows, Item::Start, Some(point));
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
        let mut search: Vec<Row> = [
            ("検索ボックスを表示", Search::Box),
            ("検索アイコンを表示", Search::Icon),
            ("表示しない", Search::Off),
        ]
        .into_iter()
        .map(|(s, e)| self.row(s, Command::Search(e), e == c.search))
        .collect();
        search.push(Row::sep());
        search.push(self.row(
            "最近追加されたものを表示",
            Command::Action(Hit::Toggle(Added)),
            c.show_added,
        ));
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
        let mut chords = vec![Row::new("選択したキーだけを使用", 0, false)];
        for s in Shortcut::ALL {
            let name = if self.failed_keys.contains(&Some(s)) {
                format!("競合　{}", s.label())
            } else {
                s.label().to_owned()
            };
            chords.push(self.row(name, Command::Chord(s), c.shortcuts.contains(&s)));
        }
        if self.failed_keys.contains(&None) {
            inputs.push(Row::new("競合　Ctrl ＋ Esc", 0, false))
        }
        inputs.push(self.action_row("入力監視を開く…", Hit::Input));
        let mut preview = vec![
            self.row(
                "ウィンドウのプレビュー",
                Command::Action(Hit::Toggle(Previews)),
                c.previews,
            ),
            self.row(
                "サムネイルに合わせて窓を拡大表示",
                Command::Action(Hit::Toggle(WindowPeek)),
                c.window_peek,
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
            Row::group("ショートカット", chords),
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
            ("透明効果", Transparent, c.transparent),
            ("タスク バーを自動的に隠す", Auto, c.auto_hide),
            ("フルスクリーン時は隠す", Fullscreen, c.hide_fullscreen),
            ("最大化した窓をバー内に収める", Fit, c.fit_windows),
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
        let p = mac::mouse();
        let point = (!self.demo && self.bar.frame.contains(p.0, p.1)).then_some(p);
        self.show_menu(rows, Item::Start, point)
    }
    pub fn option(&mut self, k: OptionKey) {
        use OptionKey::*;
        let c = &mut self.config;
        let flag = match k {
            Small => &mut c.small,
            Auto => &mut c.auto_hide,
            Fullscreen => &mut c.hide_fullscreen,
            Fit => &mut c.fit_windows,
            Added => &mut c.show_added,
            Light => &mut c.light,
            Transparent => &mut c.transparent,
            Expand => &mut c.quick_expanded,
            Previews => &mut c.previews,
            Peek => &mut c.peek,
            WindowPeek => &mut c.window_peek,
            Labels => &mut c.labels,
            Seconds => &mut c.seconds,
            View => &mut c.show_view,
            Lock => &mut c.locked,
        };
        if k == Fit && !*flag {
            if !self.ax {
                self.message("アクセシビリティを許可してから設定できます");
                return;
            }
            if !mac::confirm(
                "最大化した窓を調整しますか？",
                "バーに重なる手前の最大化した窓を縮めます。手で移動した窓やフルスクリーンは対象外です。自動非表示の間は調整しません。",
                "有効にする",
            ) {
                return;
            }
        }
        *flag = !*flag;
        if self.fly == Fly::Actions {
            self.refresh_actions()
        } else {
            self.save()
        }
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
            Chord(choice) => {
                let shortcuts = &mut self.config.shortcuts;
                if let Some(i) = shortcuts.iter().position(|s| *s == choice) {
                    shortcuts.remove(i);
                } else {
                    if !mac::confirm(
                        choice.label(),
                        "有効にすると、同じキーを使う macOS や他のアプリの操作より TenBar が優先される場合があります。",
                        "有効にする",
                    ) {
                        return;
                    }
                    shortcuts.push(choice);
                }
                self.failed_keys = keys::register(shortcuts);
                self.save();
                if self.fly == Fly::None && self.failed_keys.contains(&Some(choice)) {
                    self.message("ほかの操作と競合するキーは登録できませんでした");
                }
                return;
            }
            Language(id) => {
                if !crate::status::Input::select(&id) {
                    self.message("入力ソースを切り替えられませんでした")
                }
                self.input = crate::status::Input::current();
                self.draw_bar();
                return;
            }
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
                if let Err(e) = mac::quit(&app, force) {
                    self.message(e)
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
            Focus(app, ax) => {
                mac::activate(&app);
                ax.raise();
                return;
            }
            Find => return self.switch(Fly::Search, Item::Search),
            MinimizeGroup(list, minimize) => {
                let mut failed = 0;
                for ax in list {
                    if !ax.minimize(minimize) {
                        failed += 1
                    }
                }
                if failed != 0 {
                    self.message(&format!("{} 個のウィンドウを操作できませんでした", failed))
                }
                return;
            }
            CloseWindows(list) => {
                for ax in list {
                    if !ax.close() {
                        self.message("ウィンドウを閉じられませんでした");
                        break;
                    }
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
