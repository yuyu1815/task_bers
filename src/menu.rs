pub(crate) mod browser;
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
pub const DISPLAY_URL: &str = "x-apple.systempreferences:com.apple.Displays-Settings.extension";
pub const BATTERY_URL: &str = "x-apple.systempreferences:com.apple.Battery-Settings.extension";
pub const BT_URL: &str = "x-apple.systempreferences:com.apple.BluetoothSettings";
pub const NOTIFY_URL: &str = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
pub const ACCOUNT_URL: &str = "x-apple.systempreferences:com.apple.Users-Groups-Settings.extension";
pub const SYSTEM_URL: &str = "x-apple.systempreferences:";
pub const ACCESS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
pub const CAPTURE_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
pub const INPUT_URL: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ListenEvent";
pub const DOCK_URL: &str = "x-apple.systempreferences:com.apple.Desktop-Settings.extension?Dock";

#[derive(Clone)]
pub enum Command {
    None,
    Action(Hit),
    Edge(Edge),
    Display(u32),
    BarRows(u8),
    VerticalWidth(u16),
    Win(WinKey),
    Search(Search),
    Language(String),
    Output(crate::sound::Output),
    Notify(usize, bool),
    AddShortcut(String),
    RetrySave,
    CloseSettings,
    RemoveIndicator(usize),
    ExtraMenu(usize),
    Chord(Shortcut),
    Delay(u64),
    Pin(String, bool),
    New(String),
    OpenBrowser(App),
    SafariWindow(App, windows::Ax, String),
    BrowserWindow(App, windows::Ax, String),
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
    MacPower(crate::power::Dialog),
    Relaunch,
    RelaunchSetup,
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
        self.show_app_menu(a, win, false, false)
    }
    pub fn window_menu(&mut self, a: App) {
        self.show_app_menu(a, None, true, false)
    }
    // False means use the regular icon or app-name action.
    pub(crate) fn open_profiles(&mut self, app: &App) -> bool {
        use browser::Profiles::*;
        let Some(strategy) = browser::profiles(&app.path) else {
            return false;
        };
        match strategy {
            Standard => return false,
            Safari => {
                if !self.ax || mac::process(app).is_none() {
                    return false;
                }
                let choices = windows::extras::safari_windows(app.pid);
                let Some(index) = self.apps.iter().position(|entry| entry.path == app.path) else {
                    return false;
                };
                if choices.is_empty() {
                    return false;
                }
                self.prepare();
                self.menu.app_icon = Some(self.icon(&app.path));
                let mut rows = vec![Row::new("プロファイルを選択", 0, false)];
                for (title, item) in choices {
                    rows.push(
                        self.row(
                            &title,
                            Command::SafariWindow(app.clone(), item, title.clone()),
                            false,
                        )
                        .icon("app"),
                    );
                }
                self.show_menu(rows, Item::App(index), None);
            }
            Startup | Manager => {
                self.dismiss();
                let ok = if strategy == Manager {
                    mac::profile_manager(&app.path)
                } else {
                    mac::launch(&app.path, true)
                };
                if !ok {
                    self.message("ブラウザを開けませんでした");
                }
            }
        }
        true
    }
    pub(crate) fn taskbar_app_menu(&mut self, a: App) {
        let browser = !self.demo && browser::recognized(&a.path);
        self.show_app_menu(a, None, false, browser);
    }
    fn show_app_menu(&mut self, a: App, win: Option<Window>, windows_only: bool, browser: bool) {
        let start = (self.fly == Fly::Start).then_some(flyout::StartPosition {
            offset: self.offset,
            tiles: self.launcher.tile_offset,
            editing: self.launcher.edit_tiles,
        });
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
        self.menu.start = start;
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
        #[cfg(debug_assertions)]
        let wins = if browser && self.demo && self.ax && a.running() {
            windows::extras::browser_fixture()
                .into_iter()
                .enumerate()
                .map(|(index, (_, _, ax))| {
                    (
                        a.clone(),
                        Window {
                            ax: Some(ax),
                            title: String::new(),
                            id: index as u32 + 1,
                            minimized: false,
                            frame: self.screen,
                        },
                    )
                })
                .collect()
        } else {
            wins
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
            if browser {
                let commands = if !self.demo && self.ax && mac::process(&a).is_some() {
                    windows::extras::browser_commands(a.pid)
                } else {
                    vec![]
                };
                #[cfg(debug_assertions)]
                let commands = if self.demo && self.ax && a.running() {
                    windows::extras::browser_fixture()
                } else {
                    commands
                };
                let has_commands = !commands.is_empty();
                for (task, title, item) in commands {
                    let (label, icon) = browser::presentation(task);
                    rows.push(
                        self.row(label, Command::BrowserWindow(a.clone(), item, title), false)
                            .icon(icon),
                    );
                }
                if has_commands {
                    rows.push(Row::sep());
                }
            }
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
            let shortcut = tenbar::tray::Source::App(path.clone());
            if let Some(i) = self.config.tray.iter().position(|e| e.source == shortcut) {
                rows.push(
                    self.row("通知領域から削除", Command::RemoveIndicator(i), false)
                        .icon("tray"),
                );
            } else if self.demo || a.running() || std::path::Path::new(path).is_dir() {
                rows.push(
                    self.row("通知領域に追加", Command::AddShortcut(path.clone()), false)
                        .icon("tray"),
                );
            }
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
        let open = if browser {
            Command::OpenBrowser(a.clone())
        } else {
            Command::Action(Hit::Launch(path.clone()))
        };
        rows.push(self.row(&a.name, open, false).icon("app"));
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
        if a.running() && mac::can_quit(&a) {
            rows.push(self.quit_row(&a, &instances, &wins, false));
        }
        if !windows.is_empty() {
            rows.push(
                self.row(
                    close_label(windows.len(), wins.len()),
                    Command::CloseWindows(windows),
                    false,
                )
                .icon("close"),
            )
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
            ("アプリを終了", "quit")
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
    pub(crate) fn check_browser_menu(&mut self) {
        assert!(self.demo);
        let app = App {
            name: "Google Chrome".into(),
            path: "/Applications/Google Chrome.app".into(),
            pid: 100,
            ..self.apps[0].clone()
        };
        let ax = self.ax;
        self.ax = false;
        for pid in [0, app.pid] {
            self.show_app_menu(App { pid, ..app.clone() }, None, false, true);
            let actions = || {
                self.menu
                    .rows
                    .iter()
                    .map(|row| &self.menu_commands[row.tag])
            };
            assert_eq!(self.menu.rows[0].name, "タスク");
            assert!(matches!(
                self.menu_commands[self.menu.rows[1].tag],
                Command::New(_)
            ));
            assert!(actions().any(|c| matches!(c, Command::Pin(_, true))));
            assert!(actions().any(|c| matches!(c, Command::AddShortcut(_))));
            assert!(actions().any(|c| matches!(c, Command::OpenBrowser(_))));
            assert!(!actions().any(|c| matches!(c, Command::BrowserWindow(..))));
            assert_eq!(
                actions().any(|c| matches!(c, Command::Minimize(_))),
                pid > 0
            );
        }
        self.ax = true;
        self.config.pins.push(app.path.clone());
        self.show_app_menu(app, None, false, true);
        self.ax = ax;
        self.config.pins.pop();
        let rows = &self.menu.rows;
        let actions = || rows.iter().map(|row| &self.menu_commands[row.tag]);
        assert_eq!(
            actions()
                .filter(|c| matches!(c, Command::Focus(..)))
                .count(),
            2
        );
        assert!(actions().any(|c| matches!(c, Command::Pin(_, true))));
        assert!(actions().any(|c| matches!(c, Command::AddShortcut(_))));
        assert!(actions().any(|c| matches!(c, Command::Terminate(_, true))));
        assert!(actions().any(|c| matches!(c, Command::New(_))));
        let rows = &rows[rows.iter().position(|r| r.name == "タスク").unwrap()..];
        assert_eq!(rows[0].name, "タスク");
        for (row, label, original) in [
            (&rows[1], "新しいウィンドウ", "新規ウインドウ"),
            (
                &rows[2],
                "新しいシークレット ウィンドウ",
                "新規シークレット ウインドウ",
            ),
        ] {
            assert_eq!(row.name, label);
            assert!(
                matches!(&self.menu_commands[row.tag],Command::BrowserWindow(app, _, title) if app.pid == 100 && title == original)
            );
        }
        assert!(rows[3].name.is_empty());
        assert!(matches!(self.menu_commands[rows[4].tag], Command::New(_)));
        assert!(matches!(
            self.menu_commands[rows[5].tag],
            Command::Pin(_, true)
        ));
        assert!(matches!(
            self.menu_commands[rows[6].tag],
            Command::AddShortcut(_)
        ));
        assert!(matches!(
            self.menu_commands[rows[7].tag],
            Command::Minimize(_)
        ));
        assert!(matches!(
            self.menu_commands[rows[8].tag],
            Command::Terminate(_, true)
        ));
        assert!(rows[9].name.is_empty());
        assert!(rows.iter().all(|row| row.sub.is_empty()));
        let rows = &rows[10..];
        assert!(matches!(
            self.menu_commands[rows[0].tag],
            Command::OpenBrowser(_)
        ));
        assert!(matches!(
            self.menu_commands[rows[1].tag],
            Command::Pin(_, false)
        ));
        assert!(matches!(
            self.menu_commands[rows[2].tag],
            Command::Terminate(_, false)
        ));
        assert_eq!(rows[3].name, "すべてのウィンドウを閉じる");
        assert!(
            matches!(&self.menu_commands[rows[3].tag], Command::CloseWindows(items) if items.len() == 2)
        );
        assert_eq!(rows.len(), 4);
        self.pop.snapshot("target/shots/browser-menu.png");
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
        self.switch(Fly::Network, Item::Network)
    }
    pub fn output_menu(&mut self) {
        let selected = self.current_output.as_ref().map(|(id, _)| *id);
        let list = if self.demo {
            #[cfg(debug_assertions)]
            {
                vec![
                    crate::sound::Output::fixture(1, "内蔵スピーカー"),
                    crate::sound::Output::fixture(2, "ヘッドフォン"),
                ]
            }
            #[cfg(not(debug_assertions))]
            {
                vec![]
            }
        } else {
            crate::sound::choices()
        };
        self.prepare();
        let mut rows = vec![Row::new("再生デバイスを選択", 0, false)];
        for output in list {
            let current = Some(output.id) == selected;
            rows.push(self.row(output.name.clone(), Command::Output(output), current));
        }
        if rows.len() == 1 {
            rows.push(Row::new("選択できる機器がありません", 0, false));
        }
        rows.push(Row::sep());
        rows.push(
            self.action_row("サウンドの設定を開く", Hit::Url(SOUND_URL))
                .icon("settings"),
        );
        self.show_menu(rows, Item::Sound, None);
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
            self.action_row("設定", Hit::Preferences(crate::preferences::Page::Home)),
            self.action_row("タスク バーの設定", Hit::Settings),
            self.row("クイック設定とアクセス許可", Command::Quick, false),
            Row::sep(),
            self.action_row(
                "ロック画面の設定",
                Hit::Url("x-apple.systempreferences:com.apple.Lock-Screen-Settings.extension"),
            ),
            self.row("TenBar を再起動", Command::Relaunch, false)
                .icon("restart"),
            self.action_row("図で見る操作ガイド", Hit::Help),
            self.action_row("TenBar を終了", Hit::Quit),
        ];
        self.show_menu(rows, Item::Start, None)
    }
    pub fn power_menu(&mut self) {
        use crate::power::Dialog;
        let point = (!self.demo && !self.launcher.keyboard).then(mac::mouse);
        self.prepare();
        let rows = vec![
            Row::new("Mac", 0, false),
            self.row("スリープ…", Command::Sleep, false),
            self.row("再起動…", Command::MacPower(Dialog::Restart), false)
                .icon("restart"),
            self.row("システム終了…", Command::MacPower(Dialog::ShutDown), false)
                .icon("power"),
            self.action_row(
                "ロック画面の設定",
                Hit::Url("x-apple.systempreferences:com.apple.Lock-Screen-Settings.extension"),
            ),
            Row::sep(),
            self.row("TenBar を再起動", Command::Relaunch, false)
                .icon("restart"),
            self.action_row("図で見る操作ガイド", Hit::Help),
            self.action_row("TenBar を終了", Hit::Quit),
        ];
        self.show_menu(rows, Item::Start, point);
    }
    pub fn indicator_menu(&mut self, i: usize, pointer: bool) {
        use crate::preferences::Page;
        use tenbar::tray::Source;
        let Some(e) = self.config.tray.get(i).cloned() else {
            return;
        };
        let anchor = e.source.item(i);
        let showing = self.cells.iter().any(|(item, _)| *item == anchor);
        let point = pointer.then(mac::mouse);
        self.prepare();
        let mut rows = vec![
            Row::new(self.indicator_name(&e.source), 0, false),
            self.action_row("開く", Hit::Indicator(i)),
        ];
        if matches!(e.source, Source::Extra { menu: true, .. }) {
            rows.push(self.row("元のメニューを表示", Command::ExtraMenu(i), false));
        }
        if let Some(url) = match e.source {
            Source::Network => Some(NET_URL),
            Source::Sound => Some(SOUND_URL),
            Source::Language => Some(KEYBOARD_URL),
            Source::Actions => Some(NOTIFY_URL),
            Source::Power => Some(BATTERY_URL),
            Source::Control => Some(SYSTEM_URL),
            _ => None,
        } {
            rows.push(self.action_row("Mac の設定を開く", Hit::Url(url)));
        }
        rows.push(Row::sep());
        rows.push(self.row(
            if showing {
                "「∧」の中へ移動"
            } else if e.visible || self.config.tray_all {
                "優先してタスク バーに表示する"
            } else {
                "タスク バーに表示する"
            },
            Command::Notify(i, !showing),
            false,
        ));
        if e.source.app_path().is_some() {
            rows.push(self.row("通知領域から削除", Command::RemoveIndicator(i), false));
        }
        rows.push(
            self.action_row("通知領域の設定", Hit::Preferences(Page::Icons))
                .icon("settings"),
        );
        self.show_menu(rows, if showing { anchor } else { Item::Tray }, point)
    }
    pub fn settings_window_menu(&mut self) {
        self.prepare();
        let rows = vec![
            self.action_row("設定", Hit::Preferences(crate::preferences::Page::Home))
                .icon("settings"),
            self.action_row("タスク バーの設定", Hit::Settings),
            Row::sep(),
            self.row("ウィンドウを閉じる", Command::CloseSettings, false)
                .icon("close"),
        ];
        self.show_menu(rows, Item::Settings, None);
    }
    pub fn settings_menu(&mut self) {
        use OptionKey::*;
        self.prepare();
        let search: Vec<Row> = [
            ("表示しない", Search::Off),
            ("検索アイコンを表示", Search::Icon),
            ("検索ボックスを表示", Search::Box),
        ]
        .into_iter()
        .map(|(label, mode)| self.row(label, Command::Search(mode), self.config.search == mode))
        .collect();
        let mut rows = vec![
            Row::group("検索", search),
            self.row(
                "タスク ビュー ボタンを表示",
                Command::Action(Hit::Toggle(View)),
                self.config.show_view,
            ),
            Row::sep(),
            self.action_row("デスクトップを表示", Hit::Desktop),
            self.row("ほかのアプリを隠す", Command::HideOthers, false),
            Row::sep(),
            self.action_row("タスク バーの設定", Hit::Settings)
                .icon("settings"),
            Row::sep(),
            self.action_row("図で見る操作ガイド", Hit::Help),
            self.action_row("TenBar を終了", Hit::Quit),
        ];
        if self.store.dirty {
            rows.insert(
                0,
                self.row("未保存の設定を再度保存する", Command::RetrySave, false),
            );
        }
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
            Maximized => &mut c.hide_maximized,
            Fit => &mut c.fit_windows,
            FitTiled => &mut c.fit_tiled,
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
        };
        if matches!(k, Fit | FitTiled) && !*flag && !self.ax {
            self.message("アクセシビリティを許可してから設定できます");
            return;
        }
        if k == Fit
            && !*flag
            && !self.demo
            && !mac::confirm(
                "最大化した窓を調整しますか？",
                "バーに重なる手前の最大化した窓を縮めます。手で移動した窓やフルスクリーンは対象外です。自動非表示の間は調整しません。",
                "有効にする",
            )
        {
            return;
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
            Terminate(..) | Minimize(..) | Focus(..) | HideOthers | Language(..) | Chord(..)
                if self.demo =>
            {
                return;
            }
            Edge(e) => self.config.edge = e,
            Display(id) => self.config.display = id,
            BarRows(n) => self.config.bar_rows = n,
            VerticalWidth(w) => self.config.vertical_width = w,
            Win(w) => {
                self.config.win_key = w;
                self.have_keys = !self.demo && keys::listen(w)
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
            CloseSettings => return self.preferences_input(crate::preferences::Input::Close),
            RetrySave => {
                self.persist();
                return;
            }
            AddShortcut(path) => {
                let i =
                    tenbar::tray::insert(&mut self.config, tenbar::tray::Source::App(path), true);
                tenbar::tray::reveal(&mut self.config, i, self.bar.frame);
            }
            ExtraMenu(i) => return self.open_indicator(i, true),
            Notify(i, show) => {
                if show {
                    tenbar::tray::reveal(&mut self.config, i, self.bar.frame);
                } else {
                    tenbar::tray::move_to(&mut self.config, i, std::option::Option::None, false);
                }
            }
            RemoveIndicator(i) => {
                if self
                    .config
                    .tray
                    .get(i)
                    .is_some_and(|e| e.source.app_path().is_some())
                {
                    self.config.tray.remove(i);
                    if !self.preferences_open() {
                        self.extra_links.keep(&self.config.tray);
                    }
                }
            }
            Output(output) => {
                if self.demo {
                    return;
                }
                if !output.select() {
                    self.message("出力先を変更できません。もう一度機器を確認してください");
                    return;
                }
                self.sound = crate::sound::read();
                self.draw_bar();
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
            Pin(path, tile) => {
                let adding_tile = tile && !self.config.tiles.contains(&path);
                toggle(
                    if tile {
                        &mut self.config.tiles
                    } else {
                        &mut self.config.pins
                    },
                    &path,
                );
                if matches!(self.fly, Fly::Start | Fly::Search) {
                    if adding_tile && self.fly == Fly::Start {
                        // refresh_tiles clamps this to the last visible page.
                        self.launcher.tile_offset = self.config.tiles.len();
                    }
                    self.refresh_tiles();
                    return;
                }
            }
            Action(hit) => return self.action(hit, false),
            SafariWindow(app, item, title) => {
                if !self.demo
                    && (browser::profiles(&app.path) != Some(browser::Profiles::Safari)
                        || mac::process(&app).is_none()
                        || !windows::extras::press_safari_window(&item, &title))
                {
                    self.message("Safari のプロファイルを選び直してください");
                }
                return;
            }
            OpenBrowser(app) => {
                if !self.demo && !self.open_profiles(&app) && !mac::launch(&app.path, false) {
                    self.message("ブラウザを開けませんでした");
                }
                return;
            }
            BrowserWindow(app, item, title) => {
                if !self.demo
                    && (!browser::recognized(&app.path)
                        || mac::process(&app).is_none()
                        || !windows::extras::press_browser_command(&item, &title))
                {
                    self.message("ウィンドウを開けませんでした。ブラウザのファイルメニューを確認してください");
                }
                return;
            }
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
                if !mac::activate(&app) || !ax.raise() {
                    self.message("このウィンドウを前面に出せませんでした");
                }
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
                // An app can reject the request or open a save sheet. Never
                // retry a different target or escalate to quitting the app.
                let n = list.len();
                let sent = list.iter().take_while(|ax| ax.close()).count();
                if sent < n {
                    self.message(&format!(
                        "閉じる操作を中断しました（{n} 件中 {sent} 件に要求済み）"
                    ));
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
            MacPower(dialog) => {
                if !self.demo && !dialog.show() {
                    self.message("確認画面を開けませんでした。Apple メニューから操作してください")
                }
                return;
            }
            Relaunch | RelaunchSetup => {
                if self.demo {
                    return;
                }
                if self.store.dirty {
                    self.persist();
                    if self.store.dirty {
                        return;
                    }
                }
                if crate::power::relaunch(matches!(command, RelaunchSetup)).is_ok() {
                    self.quit();
                } else {
                    self.message("TenBar を再起動できませんでした")
                }
                return;
            }
            Sleep => {
                if !self.demo
                    && mac::confirm(
                        "Mac をスリープしますか？",
                        "作業中のアプリはそのまま残ります。",
                        "スリープ",
                    )
                    && !std::process::Command::new("/usr/bin/pmset")
                        .arg("sleepnow")
                        .status()
                        .is_ok_and(|s| s.success())
                {
                    self.message("スリープできませんでした");
                }
                return;
            }
        }
        self.save();
    }
}

// Report the actual set of AX targets. It can be smaller than the set
// visible in the window server, even when Accessibility is authorized.
fn close_label(available: usize, seen: usize) -> String {
    if available < seen {
        format!("操作可能な {available} / {seen} 窓を閉じる")
    } else if available == 1 {
        "ウィンドウを閉じる".into()
    } else {
        "すべてのウィンドウを閉じる".into()
    }
}
#[test]
fn close_menu_reports_partial_window_access() {
    assert_eq!(close_label(1, 1), "ウィンドウを閉じる");
    assert_eq!(close_label(2, 2), "すべてのウィンドウを閉じる");
    assert_eq!(close_label(1, 3), "操作可能な 1 / 3 窓を閉じる");
}
