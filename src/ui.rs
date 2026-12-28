mod controls;
mod indicators;
mod launch;
mod mixer;
mod peek;
mod previews;
pub(crate) mod setup;
#[cfg(debug_assertions)]
mod shots;
mod tiles;
mod wifi;
use crate::{
    Event, Pointer,
    keys::{self, Key},
    mac::{self, Id},
    menu::Command,
    panel::Panel,
    sound,
    status::{Battery, Input, Network},
    update::{self, Activity, Updates},
    windows::{self, Window},
};
use launch::{Category, Launcher};
#[cfg(debug_assertions)]
pub use shots::snapshots;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use tenbar::{
    calendar::Date,
    layout::{self, Item, Rect, r},
    model::{self, App, Config, Edge},
};

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Fly {
    None,
    Tip,
    Start,
    Search,
    Preview,
    Calendar,
    Actions,
    Overflow,
    Sound,
    Network,
    Battery,
    Control,
    View,
    Tray,
    Navigate,
    Jump,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Launch(String),
    Index(usize, String),
    Fold,
    Card(usize),
    Close(usize),
    PreviewSetup(usize),
    Settings,
    Preferences(crate::preferences::Page),
    Indicator(usize),
    Power,
    PowerChoice(usize),
    Menu(usize),
    Input,
    Page(i32),
    Tiles(i32),
    EditTiles,
    TileTitle(usize),
    FinishTitle(bool),
    RemoveTile(usize),
    Month(i32),
    Today,
    ZoomOut,
    PickDate(i32, i32, i32),
    Toggle(OptionKey),
    Url(&'static str),
    Volume,
    Brightness,
    Panel(Fly),
    Mixer(mixer::Action),
    Wifi(wifi::Action),
    Outputs,
    Mute,
    Access,
    Help,
    Capture,
    Login,
    Quit,
    Dismiss,
    Start,
    Desktop,
    Letter(char),
    Rail,
    Tile(usize, String),
    Category(Category),
    Inspect(usize),
    Place(&'static str),
    Pin(String, bool),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OptionKey {
    Small,
    Auto,
    Fullscreen,
    Maximized,
    Fit,
    FitTiled,
    Added,
    Light,
    Transparent,
    Expand,
    Previews,
    WindowPeek,
    Peek,
    Labels,
    Seconds,
    View,
}
#[derive(Clone)]
pub struct Card {
    pub app: App,
    pub window: Option<Window>,
}
#[derive(Debug, PartialEq, Eq)]
enum IconAction {
    Launch,
    Preview,
    Cycle,
    Activate,
    Reopen,
    Raise,
    Minimize,
}

// Only a launch can consult browser profiles. An existing window, including
// one without an AX handle, always uses the same controls for every app.
fn icon_action(app: &App, cards: &[Card], active: i32, new: bool, cycle: bool) -> IconAction {
    use IconAction::*;
    if new || !app.running() {
        return Launch;
    }
    match cards {
        [] => Activate,
        [card] if card.window.is_none() && !app.hidden => Reopen,
        [card]
            if !cycle
                && active == app.pid
                && !app.hidden
                && !card.window.as_ref().is_some_and(|w| w.minimized) =>
        {
            Minimize
        }
        [_] => Raise,
        _ if cycle => Cycle,
        _ => Preview,
    }
}

#[test]
fn running_icons_use_existing_windows_even_without_accessibility() {
    use IconAction::*;
    for path in [
        "/Applications/Google Chrome.app",
        "/Applications/Firefox.app",
        "/Applications/Safari.app",
        "/Applications/TextEdit.app",
    ] {
        let mut app = App::from_path(path);
        assert_eq!(icon_action(&app, &[], 0, false, false), Launch);
        app.pid = 42;
        let mut card = Card {
            app: app.clone(),
            window: None,
        };
        assert_eq!(
            icon_action(&app, std::slice::from_ref(&card), 42, false, false),
            Reopen
        );
        card.window = Some(Window {
            ax: None,
            title: String::new(),
            id: 1,
            minimized: false,
            frame: r(0., 0., 800., 600.),
        });
        let mut pair = [card.clone(), card];
        pair[1].window.as_mut().unwrap().id = 2;
        assert_eq!(icon_action(&app, &pair, 42, false, false), Preview);
        assert_eq!(icon_action(&app, &pair, 42, false, true), Cycle);
        assert_eq!(icon_action(&app, &pair, 42, true, false), Launch);
        assert_eq!(icon_action(&app, &pair[..1], 42, false, false), Minimize);
        assert_eq!(icon_action(&app, &pair[..1], 7, false, false), Raise);
        pair[0].window.as_mut().unwrap().minimized = true;
        assert_eq!(icon_action(&app, &pair[..1], 42, false, false), Raise);
    }
}

fn pointer_on_bar(frame: Rect, hidden: bool, covered: bool, x: f64, y: f64) -> bool {
    !(hidden && covered) && frame.touches_bar(x, y)
}

fn should_hide(
    hidden: bool,
    covered: bool,
    auto: bool,
    inside: bool,
    busy: bool,
    away: Duration,
) -> bool {
    // An explicit invocation (including keyboard navigation) lasts until
    // the flyout closes. The two-point strip only reveals normal auto-hide.
    !busy && (covered || auto && !inside && (hidden || away > Duration::from_millis(850)))
}

#[test]
fn covered_strip_is_inert_but_keyboard_flyouts_stay_visible() {
    let strip = r(-1200., 0., 1200., 2.);
    assert!(!pointer_on_bar(strip, true, true, 0., 0.));
    for auto in [false, true] {
        assert!(should_hide(true, true, auto, true, false, Duration::ZERO));
        assert!(!should_hide(
            false,
            true,
            auto,
            false,
            true,
            Duration::from_secs(2)
        ));
        assert!(should_hide(false, true, auto, true, false, Duration::ZERO));
    }
}

#[test]
fn ordinary_auto_hide_waits_then_reveals_at_the_edge() {
    let strip = r(-1200., 0., 1200., 2.);
    assert!(pointer_on_bar(strip, true, false, 0., 0.));
    assert!(!should_hide(
        false,
        false,
        true,
        false,
        false,
        Duration::from_millis(850)
    ));
    assert!(should_hide(
        false,
        false,
        true,
        false,
        false,
        Duration::from_millis(851)
    ));
    assert!(!should_hide(true, false, true, true, false, Duration::ZERO));
    assert!(!should_hide(
        true,
        false,
        false,
        false,
        false,
        Duration::ZERO
    ));
}

pub struct Bar {
    pub config: Config,
    pub updates: Updates,
    pub(crate) setup: setup::State,
    pub preferences: Option<Box<crate::preferences::Preferences>>,
    // Present while the window exists, including when minimized. Cache
    // focus separately since Preferences is borrowed during layout changes.
    pub(crate) settings_task: Option<bool>,
    indicators: indicators::Indicators,
    pub(crate) extra_links: windows::extras::Links,
    pub(crate) extra_action: Option<Receiver<windows::extras::ResultMessage>>,
    pub(crate) store: tenbar::storage::Store,
    pub demo: bool,
    pub bar: Panel,
    pub pop: Panel,
    pub screen: Rect,
    pub cells: Vec<(Item, Rect)>,
    pub hits: Vec<(Hit, Rect)>,
    pub running: Vec<App>,
    pub catalog: Vec<App>,
    pub apps: Vec<App>,
    pub icons: HashMap<String, Id>,
    pub active: i32,
    pub time: Date,
    pub hover: Option<Item>,
    pub hot: Option<Hit>,
    pub drag: Option<(String, usize)>,
    pub down: Option<(Item, f64, f64)>,
    popup_down: Option<Hit>,
    pub(crate) panel_focus: Option<Hit>,
    pub fly: Fly,
    pub anchor: Option<Item>,
    pub tip: String,
    pub cards: Vec<Card>,
    pub(crate) images: previews::Images<Id>,
    receiver: Option<previews::Batch>,
    preview_ids: Option<Receiver<Vec<previews::Identity>>>,
    peek_layer: Option<peek::Layer>,
    pub query: String,
    pub results: Vec<App>,
    pub selected: usize,
    pub offset: usize,
    pub calendar: tenbar::calendar::Calendar,
    pub launcher: Launcher,
    pub menu_commands: Vec<Command>,
    pub menu: crate::menu::Menu,
    pub have_keys: bool,
    pub ax: bool,
    pub capture: bool,
    pub login: isize,
    pub sound: Option<(f32, bool)>,
    mixer: mixer::Panel,
    pub(crate) mix: sound::Mixer,
    pub current_output: Option<(u32, String)>,
    can_mute: bool,
    pub network: Network,
    wifi: wifi::Panel,
    pub battery: Option<Battery>,
    brightness: Option<crate::brightness::Level>,
    battery_read: Instant,
    battery_retry: bool,
    pub input: Input,
    pub failed_keys: Vec<Option<model::Shortcut>>,
    pub desktop: Vec<App>,
    previous: i32,
    peeking: bool,
    minimized: Vec<windows::Ax>,
    pub hidden: bool,
    covered: bool,
    over_since: Instant,
    left: Instant,
    refreshed: Instant,
    opened: Instant,
    preview_time: Instant,
    check_permissions: Instant,
    scanned: Instant,
    last_mouse: Option<(f64, f64)>,
    hover_done: bool,
    cycle: tenbar::window_order::Cycle,
    running_order: tenbar::window_order::RunningOrder,
    last_pid: HashMap<String, i32>,
    work_area: windows::WorkArea,
    checked_windows: Instant,
    pub window_counts: HashMap<i32, usize>,
    timer: Option<Id>,
    idle: bool,
    workspace_dirty: bool,
    last_scan: Instant,
}
impl Bar {
    pub fn new(file: PathBuf, demo: bool) -> Self {
        let (mut config, store) = if demo {
            (Config::default(), tenbar::storage::Store::default())
        } else {
            tenbar::storage::Store::open(file)
        };
        let now = Instant::now();
        let power = if demo { Ok(None) } else { Battery::read() };
        if let Ok(value) = power {
            tenbar::tray::power(&mut config.tray, value.is_some());
        }
        let battery = power.ok().flatten();
        let screen = Self::screen(&config);
        let catalog = mac::catalog();
        let running = if demo { vec![] } else { mac::running() };
        let apps = model::grouped(&config.pins, &running, &catalog);
        let mut bar = Panel::new(false);
        bar.set(layout::frame(&config, screen, false));
        let cells = layout::items(&config, bar.frame, apps.len());
        let ax = !demo && windows::trusted();
        let capture = !demo && windows::screen_access();
        Self {
            setup: setup::State::new(demo, ax, capture, &config.setup, &store),
            config,
            updates: Updates::default(),
            preferences: None,
            settings_task: None,
            indicators: Default::default(),
            extra_links: Default::default(),
            extra_action: None,
            store,
            demo,
            bar,
            pop: Panel::new(true),
            screen,
            cells,
            hits: vec![],
            running,
            catalog,
            apps,
            icons: HashMap::new(),
            active: mac::front(),
            time: Date::now(),
            hover: None,
            hot: None,
            drag: None,
            down: None,
            popup_down: None,
            panel_focus: None,
            fly: Fly::None,
            anchor: None,
            tip: String::new(),
            cards: vec![],
            images: Default::default(),
            receiver: None,
            preview_ids: None,
            peek_layer: None,
            query: String::new(),
            results: vec![],
            selected: 0,
            offset: 0,
            calendar: Default::default(),
            launcher: Launcher::default(),
            menu_commands: vec![],
            menu: Default::default(),
            have_keys: false,
            ax,
            capture,
            login: if demo { 0 } else { mac::login_status() },
            current_output: None,
            can_mute: demo,
            mixer: Default::default(),
            mix: Default::default(),
            wifi: Default::default(),
            sound: if demo {
                Some((0.64, false))
            } else {
                sound::read()
            },
            battery,
            brightness: None,
            battery_read: now,
            battery_retry: power.is_err(),
            network: if demo {
                Network::Connected
            } else {
                Network::read()
            },
            input: if demo {
                Input::default()
            } else {
                Input::current()
            },
            failed_keys: vec![],
            desktop: vec![],
            previous: 0,
            peeking: false,
            minimized: vec![],
            hidden: false,
            covered: false,
            over_since: now,
            left: now,
            refreshed: now,
            opened: now,
            preview_time: now,
            check_permissions: now,
            scanned: now,
            last_mouse: None,
            hover_done: false,
            cycle: Default::default(),
            running_order: Default::default(),
            last_pid: Default::default(),
            work_area: Default::default(),
            checked_windows: now,
            window_counts: HashMap::new(),
            timer: None,
            idle: false,
            workspace_dirty: false,
            last_scan: now,
        }
    }
    fn screen(c: &Config) -> Rect {
        let displays = mac::screens();
        displays
            .iter()
            .find(|d| d.0 == c.display)
            .or_else(|| displays.first())
            .map(|d| d.2)
            .unwrap_or(r(0., 0., 1024., 720.))
    }
    fn update_screen(&mut self, notified: bool) {
        let screen = Self::screen(&self.config);
        // Only defer a temporary menu-bar change during polling. A screen
        // notification can also mean a resolution change or a disconnection.
        if !notified
            && self.fly != Fly::None
            && (screen.x, screen.y, screen.w) == (self.screen.x, self.screen.y, self.screen.w)
            && screen.h != self.screen.h
        {
            return;
        }
        // AppKit can move the panel even when our cached screen is unchanged.
        self.bar.refresh_frame();
        if screen != self.screen
            || self.bar.frame != layout::frame(&self.config, screen, self.hidden)
        {
            self.dismiss();
            self.screen = screen;
            self.work_area.pause();
            self.last_mouse = None;
            self.checked_windows = Instant::now() - Duration::from_secs(1);
            self.layout();
        }
    }
    pub fn run(&mut self) {
        if !self.demo {
            self.mix.start(&self.config);
        }
        self.bar
            .material(self.config.light, self.config.transparent);
        if self.timer.is_none() {
            self.timer = Some(self.bar.timer());
        }
        self.check_windows(Instant::now());
        self.have_keys = keys::listen(self.config.win_key);
        self.failed_keys = keys::register(&self.config.shortcuts);
        self.draw_bar();
        self.note_active(self.active);
        self.bar.show(false);
    }
    pub fn icon(&mut self, path: &str) -> Id {
        self.icons
            .entry(path.into())
            .or_insert_with(|| {
                #[cfg(debug_assertions)]
                if self.demo
                    && let Some(icon) = shots::system_icon(path)
                {
                    return icon;
                }
                mac::icon(path)
            })
            .clone()
    }
    fn regroup(&mut self) {
        self.apps = model::grouped(&self.config.pins, &self.running, &self.catalog);
        self.running_order
            .restore(&mut self.apps, self.config.pins.len());
        self.last_pid.retain(|path, pid| {
            self.running
                .iter()
                .any(|a| a.pid == *pid && a.path == *path)
        });
        self.refresh_tasks();
    }
    pub(crate) fn refresh_tasks(&mut self) {
        self.cells = layout::task_buttons(
            &self.config,
            self.bar.frame,
            self.apps.len(),
            self.settings_task.is_some(),
        );
    }
    fn layout(&mut self) {
        if !self.demo {
            self.bar
                .material(self.config.light, self.config.transparent)
        }
        self.work_area.configure(&self.config);
        if self.hidden {
            self.work_area.pause();
        }
        self.bar.fullscreen_strip(self.hidden && self.covered);
        self.bar
            .set(layout::frame(&self.config, self.screen, self.hidden));
        self.regroup();
        self.draw_bar();
    }
    pub fn save(&mut self) {
        self.dismiss();
        self.work_area.pause();
        self.hidden = self.covered;
        if !self.demo {
            self.screen = Self::screen(&self.config);
        }
        self.checked_windows = Instant::now() - Duration::from_secs(1);
        self.check_permissions = Instant::now() - Duration::from_secs(3);
        self.layout();
        self.persist();
    }
    pub fn persist(&mut self) {
        if !self.demo
            && let Err(e) = self.store.put(&self.config)
        {
            eprintln!("Settings write: {e}");
            self.message("設定は未保存です。バーの右クリックから保存を再試行できます");
        }
        self.refresh_preferences();
    }
    pub fn item_at(&self, x: f64, y: f64) -> Option<Item> {
        layout::button_at(&self.cells, self.bar.frame, x, y)
    }
    fn hit_at(&self, x: f64, y: f64) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(_, b)| b.contains(x, y))
            .map(|(i, _)| i.clone())
    }
    pub fn cell(&self, item: Item) -> Rect {
        self.cells
            .iter()
            .find(|(i, _)| *i == item)
            .or_else(|| {
                tenbar::tray::index(&self.config, item)?;
                self.cells.iter().find(|(i, _)| *i == Item::Tray)
            })
            .map(|(_, b)| *b)
            .unwrap_or(r(0., 0., 40., 40.))
    }
    pub fn dismiss(&mut self) {
        if self.fly != Fly::None {
            self.clear_indicator_drag();
            if matches!(self.fly, Fly::Start | Fly::Search) {
                self.end_editor();
                self.launcher.power = None;
                self.launcher.drag_target = None;
                self.launcher.renaming = None;
            }
            if self.fly == Fly::Navigate && !self.demo {
                self.bar.finish_editing()
            }
            if self.fly == Fly::Jump {
                self.menu.reset();
                self.menu_commands.clear();
            }
            self.pop.hide();
            if self.icons.len() > 48 {
                self.icons.retain(|p, _| {
                    self.apps.iter().any(|app| app.path == *p) || self.config.tiles.contains(p)
                });
            }
            self.current_output = None;
            self.brightness = None;
            if self.fly == Fly::Sound {
                self.finish_mixer();
                self.mix.panel(false, &[]);
            }
            self.mixer = Default::default();
            self.wifi = Default::default();
            self.fly = Fly::None;
            self.anchor = None;
            self.hot = None;
            self.popup_down = None;
            self.panel_focus = None;
            self.cards.clear();
            self.peek_layer = None;
            self.images.clear();
            self.preview_ids = None;
            self.receiver = None;
            self.hits.clear();
            self.query.clear();
            self.results.clear();
            self.draw_bar();
        }
        self.hover_done = true;
        self.left = Instant::now();
    }
    pub fn refresh_actions(&mut self) {
        self.layout();
        self.position(396., self.screen.h);
        if !self.demo {
            self.pop
                .material(self.config.light, self.config.transparent)
        }
        self.draw_popup();
        self.persist()
    }
    fn position(&mut self, w: f64, h: f64) {
        let b = self.bar.frame;
        let v = self.config.edge.vertical();
        let mut panel = layout::popup(
            self.config.edge,
            b,
            self.screen,
            self.cell(self.anchor.unwrap_or(Item::Start)),
            w.min(self.screen.w - if v { b.w } else { 0. }),
            h.min(self.screen.h - if v { 0. } else { b.h }),
            self.fly == Fly::Start,
        );
        if self.fly == Fly::Search && !v {
            let start = b.x + self.cell(Item::Search).x;
            panel.x = start
                .min(self.screen.x + self.screen.w - panel.w)
                .max(self.screen.x);
        }
        if self.fly == Fly::Jump {
            panel = self.menu.place(panel, self.screen);
        }
        self.pop.set(panel);
        self.pop.grips(if self.fly == Fly::Start {
            self.start_grips()
        } else {
            [None, None]
        });
    }
    pub fn open(&mut self, fly: Fly, item: Item, focus: bool) {
        self.work_area.pause();
        if self.hidden {
            self.hidden = false;
            self.layout()
        }
        self.fly = fly;
        self.anchor = Some(item);
        self.hot = None;
        self.hover_done = true;
        self.offset = 0;
        self.selected = 0;
        self.calendar = Default::default();

        self.opened = Instant::now();
        let (w, h) = match fly {
            Fly::None => return,
            Fly::Tip => (
                (self.tip.chars().count() as f64 * 13. + 20.).clamp(60., 600.),
                30.,
            ),
            Fly::Start | Fly::Search => self.prepare_launcher(),
            Fly::Preview => self.preview_layout().size,
            Fly::Jump => self.menu.size(self.screen.h),
            Fly::Calendar => (360., 456.),
            Fly::Actions => {
                self.refresh_permissions();
                (396., self.screen.h)
            }
            Fly::Network => self.prepare_wifi(),
            Fly::Battery => self.prepare_controls(false),
            Fly::Control => self.prepare_controls(true),
            Fly::Sound => {
                if self.demo {
                    self.current_output = Some((1, "内蔵スピーカー".into()));
                } else {
                    self.sound = sound::read();
                    self.refresh_output();
                }
                self.prepare_mixer()
            }
            Fly::Tray => self.measure_indicators(),
            Fly::View => {
                self.collect_cards();
                (self.screen.w, self.screen.h)
            }
            Fly::Navigate => return,
            Fly::Overflow => {
                let count = self
                    .cells
                    .iter()
                    .filter(|(i, _)| matches!(i, Item::App(_)))
                    .count();
                self.results = self.apps.iter().skip(count).cloned().collect();
                (332., 74. + (self.results.len().clamp(1, 10) as f64) * 42.)
            }
        };
        if !self.demo {
            self.pop.material(
                self.config.light,
                self.config.transparent && fly != Fly::Tip,
            );
        }
        self.position(w, h);
        if matches!(self.fly, Fly::View | Fly::Preview) {
            self.request_previews()
        }
        self.draw_popup();
        self.draw_bar();
        if !self.demo {
            let editing = matches!(fly, Fly::Start | Fly::Search);
            self.pop.show(focus && !editing);
            if fly != Fly::Tip {
                let (edge, distance) = match fly {
                    Fly::Actions => (Edge::Right, 26.),
                    Fly::Start | Fly::Search => (self.config.edge, 22.),
                    Fly::View => (self.config.edge, 0.),
                    _ => (self.config.edge, 7.),
                };
                self.pop.animate(edge, distance);
            }
            if editing {
                self.show_editor(true)
            }
        }
    }
    pub fn switch(&mut self, fly: Fly, item: Item) {
        let closing = self.fly == fly;
        self.dismiss();
        if !closing {
            self.open(fly, item, true)
        }
    }
    pub fn message(&mut self, msg: &str) {
        self.dismiss();
        self.tip = msg.into();
        self.open(Fly::Tip, self.hover.unwrap_or(Item::Start), false)
    }
    pub fn start(&mut self) {
        if self.fly == Fly::Search {
            self.dismiss()
        } else {
            self.switch(Fly::Start, Item::Start)
        }
    }
    fn showing_desktop(&self) -> bool {
        !self.desktop.is_empty() || !self.minimized.is_empty()
    }
    fn desktop(&mut self) {
        self.dismiss();
        if self.demo {
            return;
        }
        if self.peeking {
            self.peeking = false;
            return;
        }
        if self.showing_desktop() {
            self.restore_desktop();
            return;
        }
        self.previous = mac::front();
        for app in mac::running().into_iter().filter(|a| !a.hidden) {
            if mac::can_quit(&app) {
                if mac::hide(&app) {
                    self.desktop.push(app)
                }
            } else if self.ax {
                for win in windows::list(app.pid) {
                    if !win.minimized
                        && let Some(ax) = win.ax
                        && ax.minimize(true)
                    {
                        self.minimized.push(ax)
                    }
                }
            }
        }
    }
    fn restore_desktop(&mut self) {
        self.peeking = false;
        for win in self.minimized.drain(..) {
            win.minimize(false);
        }
        for app in self.desktop.drain(..) {
            mac::unhide(&app)
        }
        if let Some(previous) = mac::running().iter().find(|app| app.pid == self.previous) {
            mac::activate(previous);
        }
    }
    fn collect_cards(&mut self) {
        self.cards.clear();
        if self.demo {
            self.cards.extend(self.running.iter().map(|a| Card {
                app: a.clone(),
                window: None,
            }));
            return;
        }
        let pids = self.running.iter().map(|a| a.pid).collect::<Vec<_>>();
        let mut all = windows::for_apps(&pids);
        for app in &self.running {
            let wins = all.remove(&app.pid).unwrap_or_default();
            if wins.is_empty() {
                if app.hidden {
                    self.cards.push(Card {
                        app: app.clone(),
                        window: None,
                    })
                }
                continue;
            }
            self.cards.extend(wins.into_iter().map(|win| Card {
                app: app.clone(),
                window: Some(win),
            }))
        }
        self.cards.sort_by_key(|c| c.app.pid != self.active);
    }
    pub fn card_count(&self) -> usize {
        if self.fly == Fly::View {
            let (cols, rows) =
                layout::view_grid(self.pop.frame.w, self.pop.frame.h, self.cards.len());
            return (cols * rows).min(self.cards.len());
        }
        self.preview_layout().page(self.offset).len()
    }
    pub fn stacked(&self, app: &App) -> bool {
        app.running()
            && self
                .running
                .iter()
                .filter(|a| a.path == app.path)
                .map(|a| self.window_counts.get(&a.pid).copied().unwrap_or(1))
                .sum::<usize>()
                > 1
    }
    pub(crate) fn cards_for(&self, a: &App) -> Vec<Card> {
        let mut cards = vec![];
        let mut group: Vec<_> = self.running.iter().filter(|p| p.path == a.path).collect();
        let previous = self.last_pid.get(&a.path);
        group.sort_by_key(|app| (app.pid != self.active, Some(&app.pid) != previous));
        let pids = group.iter().map(|app| app.pid).collect::<Vec<_>>();
        let mut all = if self.demo {
            HashMap::new()
        } else {
            windows::for_apps(&pids)
        };
        for app in group {
            let wins = all.remove(&app.pid).unwrap_or_default();
            if wins.is_empty() {
                cards.push(Card {
                    app: app.clone(),
                    window: None,
                })
            } else {
                cards.extend(wins.into_iter().map(|window| Card {
                    app: app.clone(),
                    window: Some(window),
                }))
            }
        }
        cards
    }
    fn preview(&mut self, index: usize, cards: Vec<Card>, focus: bool) {
        self.dismiss();
        if cards.is_empty() {
            return;
        }
        self.cards = cards;
        self.open(Fly::Preview, Item::App(index), focus);
    }
    fn app_click(&mut self, index: usize, new: bool, cycle: bool) {
        let Some(app) = self.apps.get(index).cloned() else {
            return;
        };
        let close_group = self.fly == Fly::Preview
            && self.anchor == Some(Item::App(index))
            && self.pop.key()
            && self.cards.len() > 1
            && !new
            && !cycle;
        self.dismiss();
        if self.demo || close_group {
            return;
        }
        if !cycle {
            self.cycle.clear()
        }
        let cards = if !new && app.running() {
            self.cards_for(&app)
        } else {
            vec![]
        };
        match icon_action(&app, &cards, self.active, new, cycle) {
            IconAction::Launch => {
                if !new && !cycle && self.open_profiles(&app) {
                    return;
                }
                if !mac::launch(&app.path, new) {
                    self.message("アプリが見つかりません。右クリックでピン留めを外せます。")
                }
            }
            IconAction::Preview => self.preview(index, cards, true),
            IconAction::Cycle => {
                let keys = cards
                    .iter()
                    .map(|card| (card.app.pid, card.window.as_ref().map_or(0, Window::token)))
                    .collect::<Vec<_>>();
                let active = cards.iter().any(|c| c.app.pid == self.active);
                let to = self.cycle.next(&app.path, &keys, active);
                self.raise(&cards[to]);
            }
            IconAction::Activate => {
                mac::activate(&app);
            }
            IconAction::Reopen => {
                mac::launch(&app.path, false);
            }
            IconAction::Raise => self.raise(&cards[0]),
            IconAction::Minimize => {
                let card = &cards[0];
                if let Some(ax) = card.window.as_ref().and_then(|w| w.ax.as_ref()) {
                    if !ax.minimize(true) {
                        self.message("この窓は最小化できません。アプリ全体は右クリックで隠せます");
                    }
                } else if self.ax || self.stacked(&app) {
                    self.message("この窓を最小化できません。右クリックでアプリ全体を隠せます");
                } else if !mac::hide(&app) {
                    self.message("アプリを隠せませんでした");
                }
            }
        }
    }
    fn raise(&mut self, card: &Card) {
        if self.demo {
            return;
        }
        if !mac::activate(&card.app) {
            self.message("アプリを開けませんでした");
        } else if let Some(ax) = card.window.as_ref().and_then(|w| w.ax.as_ref())
            && !ax.raise()
        {
            self.message("選んだウィンドウを前面に出せませんでした");
        }
    }
    fn activate_item(&mut self, item: Item, new: bool, ctrl: bool) {
        match item {
            Item::Extra(i) => self.open_indicator(i, false),
            Item::Start => self.start(),
            Item::Search => self.search(),
            Item::View => self.switch(Fly::View, item),
            Item::App(index) => self.app_click(index, new, ctrl),
            Item::Settings => self.toggle_preferences(),
            Item::Clock => self.switch(Fly::Calendar, item),
            Item::Actions => self.switch(Fly::Actions, item),
            Item::Sound => self.switch(Fly::Sound, item),
            Item::Network => self.network_menu(),
            Item::Language => self.input_menu(),
            Item::Tray => self.switch(Fly::Tray, item),
            Item::Overflow => self.switch(Fly::Overflow, item),
            Item::Desktop => self.desktop(),
        }
    }
    fn over(&mut self, item: Item) {
        self.hover_done = true;
        if item == Item::Desktop && self.config.peek && !self.showing_desktop() {
            self.desktop();
            self.peeking = true;
            return;
        }
        if let Item::App(i) = item
            && let Some(a) = self.apps.get(i)
            && a.running()
            && self.config.previews
        {
            let cards = self.cards_for(a);
            if cards.iter().any(|c| c.window.is_some() || c.app.hidden) {
                self.preview(i, cards, false);
                return;
            }
        }
        self.tip = match item {
            Item::Start => "スタート",
            Item::Search => "検索",
            Item::View => "タスク ビュー",
            Item::Settings => "設定",
            Item::App(i) => self.apps.get(i).map_or("", |a| a.name.as_str()),
            Item::Clock => {
                self.tip = format!(
                    "{}年{}月{}日  {}曜日",
                    self.time.year,
                    self.time.month,
                    self.time.day,
                    tenbar::calendar::weekday(self.time.year, self.time.month, self.time.day)
                );
                self.open(Fly::Tip, item, false);
                return;
            }
            Item::Actions => "アクション センター",
            Item::Desktop => "デスクトップの表示",
            Item::Tray => "隠れているインジケーターを表示します",
            Item::Network => self.network.description(),
            Item::Language => &self.input.name,
            Item::Sound => {
                self.tip = match self.sound {
                    Some((_, true)) => "ミュート".into(),
                    Some((v, false)) => format!("音量  {}%", (v * 100.).round()),
                    None => "サウンド設定".into(),
                };
                self.open(Fly::Tip, item, false);
                return;
            }
            Item::Extra(i) => {
                self.tip = self
                    .config
                    .tray
                    .get(i)
                    .map_or_else(String::new, |e| self.indicator_name(&e.source));
                self.open(Fly::Tip, item, false);
                return;
            }
            Item::Overflow => "その他のアプリ",
        }
        .to_string();
        self.open(Fly::Tip, item, false)
    }
    fn menu_focused(&self) -> bool {
        self.pop.key()
            || self.menu.has_focus()
            || (matches!(self.fly, Fly::Start | Fly::Search | Fly::Navigate) && self.bar.key())
    }
    fn tracking_popup(&self, x: f64, y: f64) -> bool {
        self.popup_down.is_some()
            || self.down.is_some()
            || self.indicator_held()
            || pointer_on_bar(self.bar.frame, self.hidden, self.covered, x, y)
            || (self.fly != Fly::Navigate && self.pop.frame.contains(x, y))
            || self.menu.tracking(x, y)
    }

    fn auto_hide(&mut self, inside: bool, now: Instant) -> bool {
        let busy = self.fly != Fly::None || self.down.is_some() || self.indicator_held();
        let hidden = should_hide(
            self.hidden,
            self.covered,
            self.config.auto_hide,
            inside,
            busy,
            now.saturating_duration_since(self.left),
        );
        if hidden == self.hidden {
            return false;
        }
        self.hidden = hidden;
        // Re-evaluate even a stationary pointer after the frame changes.
        self.hover = None;
        self.last_mouse = None;
        self.hover_done = false;
        self.layout();
        true
    }

    fn check_windows(&mut self, now: Instant) {
        self.checked_windows = now;
        // Test overlap against the expanded bar, even when we're only
        // showing the two-point reveal strip. Otherwise it oscillates.
        let bar = layout::frame(&self.config, self.screen, false);
        let scan = windows::overview(self.active, &self.config, bar, self.ax);
        let allowed = self.ax
            && !self.hidden
            && self.fly == Fly::None
            && self.down.is_none()
            && !self.indicator_held()
            && objc2_app_kit::NSEvent::pressedMouseButtons() == 0;
        let covered = self.work_area.update(&self.config, &scan, allowed);
        let redraw = self.window_counts != scan.counts;
        self.window_counts = scan.counts;
        if self.covered != covered {
            self.covered = covered;
            // Update click-through even when switching between hidden states.
            let (x, y) = mac::mouse();
            if !self.auto_hide(self.bar.frame.touches_bar(x, y), now) {
                self.layout();
            }
        } else if redraw {
            self.draw_bar();
        }
    }
    fn tick(&mut self) {
        let now = Instant::now();
        let (x, y) = mac::mouse();
        let b = self.bar.frame;
        let p = self.pop.frame;
        let inside = pointer_on_bar(b, self.hidden, self.covered, x, y);
        let in_pop = !matches!(self.fly, Fly::None | Fly::Navigate) && p.contains(x, y);
        if inside || in_pop {
            self.left = now
        }
        let resized = self.auto_hide(inside, now);
        let idle =
            !inside && self.fly == Fly::None && self.down.is_none() && !self.indicator_held();
        if (idle || self.idle != idle)
            && let Some(timer) = &self.timer
        {
            unsafe {
                // Only ordinary auto-hide needs to watch for edge entry.
                let delay = if self.hidden && !self.covered {
                    0.08f64
                } else if idle {
                    self.setup.idle_delay(self.setup_open())
                } else {
                    0.04
                };
                let fire: Id =
                    objc2::msg_send![objc2::class!(NSDate),dateWithTimeIntervalSinceNow:delay];
                let _: () = objc2::msg_send![&**timer,setFireDate:&*fire];
            }
        }
        self.idle = idle;
        if resized {
            return;
        }
        if Some((x, y)) != self.last_mouse || self.down.is_some() {
            self.last_mouse = Some((x, y));
            let hover = if inside {
                self.item_at(x - b.x, b.y + b.h - y)
            } else {
                None
            };
            if self.peeking && hover != Some(Item::Desktop) {
                self.restore_desktop()
            }
            if self.hover != hover {
                self.hover = hover;
                self.over_since = now;
                self.hover_done = false;
                if self.fly == Fly::Tip {
                    self.dismiss();
                    self.hover_done = false;
                }
                self.draw_bar()
            }
            if self.fly != Fly::None {
                let hot = if in_pop {
                    self.hit_at(x - p.x, p.y + p.h - y)
                } else {
                    None
                };
                if self.fly == Fly::Start
                    && in_pop
                    && self.launcher.focus != tenbar::launcher::Focus::Idle
                {
                    self.launcher.focus = tenbar::launcher::Focus::Idle;
                    self.launcher.keyboard = false;
                    self.draw_popup();
                }
                if self.hot != hot {
                    self.panel_focus = None;
                    self.hot = hot;
                    self.draw_popup()
                }
            }
        }
        self.hover_rail(x, y);
        if self.fly == Fly::Network {
            self.poll_wifi();
        }
        if self.fly == Fly::Jump {
            self.track_menu(x, y);
        }
        if inside
            && self.fly == Fly::None
            && !self.hover_done
            && self.down.is_none()
            && !self.indicator_held()
            && self.over_since.elapsed() >= Duration::from_millis(self.config.delay_ms)
            && let Some(i) = self.hover
        {
            self.over(i)
        }
        // Keep the first preview visible while crossing a group boundary.
        // Briefly passing over an intervening icon must not switch groups.
        if self.fly == Fly::Preview
            && inside
            && self.down.is_none()
            && self.hover != self.anchor
            && self.over_since.elapsed() >= Duration::from_millis(90)
            && let Some(target) = self.hover
        {
            self.dismiss();
            self.hover_done = false;
            if matches!(target, Item::App(_)) {
                self.over(target)
            }
        }
        if matches!(self.fly, Fly::Preview | Fly::View) {
            let away = if self.fly == Fly::Preview {
                !in_pop
                    && ((!inside && self.left.elapsed().as_millis() > 320)
                        || (inside
                            && self.hover.is_none()
                            && self.over_since.elapsed().as_millis() > 320))
            } else {
                !self.pop.key()
                    && !self.tracking_popup(x, y)
                    && self.opened.elapsed().as_millis() > 300
            };
            if away {
                self.dismiss()
            } else {
                self.poll_previews(now);
                self.update_peek(now, in_pop);
            }
        } else if self.fly == Fly::Tip {
            if (!inside && self.opened.elapsed().as_millis() > 1400)
                || self.opened.elapsed().as_secs() > 5
            {
                self.dismiss()
            }
        } else if self.fly != Fly::None
            && !self.tracking_popup(x, y)
            && !self.menu_focused()
            && self.opened.elapsed().as_millis() > 300
            && self.left.elapsed().as_millis() > 300
        {
            self.dismiss()
        }
        if self.workspace_dirty || self.refreshed.elapsed() >= Duration::from_millis(450) {
            self.refreshed = now;
            let scan = self.workspace_dirty || self.last_scan.elapsed().as_secs() >= 5;
            let front = if scan { mac::front() } else { self.active };
            let mut changed = false;
            if scan && self.down.is_none() {
                self.last_scan = now;
                self.workspace_dirty = false;
                let apps = mac::running();
                changed = apps != self.running;
                self.running = apps;
            }
            let time = Date::now();

            if (self.battery.is_some() || self.battery_retry)
                && self.battery_read.elapsed()
                    >= Duration::from_secs(if matches!(self.fly, Fly::Battery | Fly::Control) {
                        3
                    } else {
                        30
                    })
                && self.fly != Fly::Jump
                && !self.indicator_held()
                && self.down.is_none()
                && self.refresh_battery(now)
                && matches!(self.fly, Fly::Tray | Fly::Battery | Fly::Control)
            {
                self.draw_popup();
            }
            let network = Network::read();
            let input = Input::current();
            let volume = sound::read();
            let sound_changed = volume != self.sound;
            let info_changed = sound_changed || network != self.network || self.input != input;
            let redraw = changed
                || network != self.network
                || self.input != input
                || sound_changed
                || self.active != front
                || self.time.minute != time.minute
                || (self.config.seconds && time.second != self.time.second);
            self.time = time;
            self.sound = volume;
            self.network = network;
            self.input = input;
            if info_changed {
                if self.indicator_settings_open() {
                    self.refresh_preferences();
                }
                if self.fly == Fly::Tray {
                    self.draw_popup();
                }
            }
            let active_changed = front != self.active;
            if active_changed {
                self.note_active(front);
                self.check_permissions = now - Duration::from_secs(3)
            }
            self.active = front;
            if active_changed || self.checked_windows.elapsed() >= Duration::from_millis(900) {
                self.check_windows(now);
            }
            if changed && self.down.is_none() {
                if self.fly == Fly::Navigate {
                    self.dismiss();
                }
                self.regroup();
                if matches!(self.fly, Fly::Preview | Fly::View)
                    && self
                        .cards
                        .iter()
                        .any(|c| !self.running.iter().any(|a| a.pid == c.app.pid))
                {
                    self.dismiss()
                }
            }
            if redraw {
                self.draw_bar()
            }
            if self.fly == Fly::Calendar {
                self.draw_popup()
            }
            if self.fly == Fly::Control {
                self.poll_controls(info_changed);
            }
            if self.fly == Fly::Sound && (self.refresh_output() || sound_changed) {
                self.draw_popup()
            }
            self.mix.panel(self.fly == Fly::Sound, &self.running);
        }
        self.poll_mixer();
        if self.check_permissions.elapsed().as_secs() >= if self.setup_open() { 1 } else { 3 } {
            self.check_permissions = now;
            self.bar
                .material(self.config.light, self.config.transparent);
            self.update_screen(false);
            self.refresh_permissions();
            if self.fly == Fly::Actions {
                self.draw_popup()
            }
        }
    }
    pub fn rows(&self) -> usize {
        let h = self.pop.frame.h;
        match self.fly {
            Fly::Start => (((h - 8.) / tenbar::launcher::ROW).floor() as usize).max(1),
            Fly::Search => self.search_rows(),
            Fly::Preview | Fly::View => self.card_count().max(1),
            _ => (((h - 74.) / 42.).round() as usize).max(1),
        }
    }
    fn scroll(&mut self, amount: i32) {
        if self.fly == Fly::Preview {
            let strip = self.preview_layout();
            let offset = strip.scroll(self.offset, amount);
            if offset != self.offset {
                self.selected = self.selected.clamp(offset, strip.page(offset).end - 1);
                self.switch_preview_page(offset);
            }
            return;
        }
        let length = if matches!(self.fly, Fly::Start | Fly::Search) {
            self.launch_length()
        } else if self.fly == Fly::View {
            self.cards.len()
        } else {
            self.results.len()
        };
        let (cols, rows) = if self.fly == Fly::View {
            layout::view_grid(self.pop.frame.w, self.pop.frame.h, length)
        } else {
            (1, self.rows())
        };
        let max = length.div_ceil(cols).saturating_sub(rows);
        let delta = if self.fly == Fly::View && amount.unsigned_abs() > 1 {
            amount as isize / cols as isize
        } else {
            amount as isize
        };
        let previous = self.offset;
        self.offset = (self.offset / cols).saturating_add_signed(delta).min(max) * cols;
        self.selected = self
            .selected
            .max(self.offset)
            .min(self.offset + cols * rows - 1)
            .min(length.saturating_sub(1));
        self.hot = None;
        if self.fly == Fly::View && self.offset != previous {
            self.request_previews()
        }
        self.draw_popup();
    }
    fn step(&mut self, reverse: bool) {
        if matches!(self.fly, Fly::Start | Fly::Search) {
            self.step_launcher(reverse);
            return;
        }
        let n = if matches!(self.fly, Fly::Preview | Fly::View) {
            self.cards.len()
        } else {
            self.results.len()
        };
        if n == 0 {
            return;
        }
        self.selected = (self.selected + if reverse { n - 1 } else { 1 }) % n;
        self.follow_selection(n);
    }
    fn follow_selection(&mut self, n: usize) {
        if self.fly == Fly::Preview {
            self.switch_preview_page(self.preview_layout().page(self.selected).start);
            return;
        }
        let (cols, rows) = if self.fly == Fly::View {
            layout::view_grid(self.pop.frame.w, self.pop.frame.h, n)
        } else {
            (1, self.rows())
        };
        self.hot = None;
        let previous = self.offset;
        self.offset = layout::grid_offset(self.offset, self.selected, cols, rows);
        if self.fly == Fly::View && self.offset != previous {
            self.request_previews()
        }
        self.draw_popup();
    }
    fn navigate(&mut self, tray: bool, reverse: bool) {
        if self.fly != Fly::Navigate {
            self.work_area.pause();
            self.dismiss();
            if self.hidden {
                self.hidden = false;
                self.layout()
            }
        }
        if let Some(i) = layout::navigate(&self.cells, self.anchor, tray, reverse) {
            self.fly = Fly::Navigate;
            self.anchor = Some(i);
            self.opened = Instant::now();
            self.draw_bar();
            if !self.demo {
                self.bar.show(true)
            }
        }
    }
    fn navigation_key(&mut self, code: u16) {
        let Some(item) = self.anchor else {
            self.dismiss();
            return;
        };
        let tray = !matches!(item, Item::App(_) | Item::Settings | Item::Overflow);
        match code {
            53 => self.dismiss(),
            123 | 126 => self.navigate(tray, true),
            124 | 125 => self.navigate(tray, false),
            48 | tenbar::launcher::BACK_TAB => self.navigate(!tray, code != 48),
            36 | 76 | 49 => {
                self.dismiss();
                self.activate_item(item, false, false);
                if self.fly == Fly::Tray {
                    self.select_first_indicator();
                }
            }
            109 | 110 => {
                if let Some(i) = tenbar::tray::index(&self.config, item) {
                    self.indicator_menu(i, false);
                    return;
                }
                if item == Item::Settings {
                    self.settings_window_menu();
                    return;
                }
                if item == Item::Tray {
                    self.show_preferences(crate::preferences::Page::Icons);
                    return;
                }
                if let Item::App(i) = item
                    && let Some(app) = self.apps.get(i).cloned()
                {
                    self.app_menu(app, None)
                }
            }
            _ => {}
        }
    }
    fn quick_key(&mut self, code: u16) {
        if code == 53 {
            self.dismiss();
            return;
        }
        if self.hits.is_empty() {
            return;
        }
        if self.fly == Fly::Control && self.brightness_key(code) {
            return;
        }
        if matches!(self.fly, Fly::Control | Fly::Sound)
            && matches!(code, 123..=126)
            && (self.panel_focus == Some(Hit::Volume)
                || self.fly == Fly::Sound && self.panel_focus.is_none())
            && let Some((v, _)) = self.sound
        {
            self.panel_focus = Some(Hit::Volume);
            let delta = if matches!(code, 124 | 126) {
                0.02
            } else {
                -0.02
            };
            self.set_volume(Some(v + delta));
            return;
        }
        if matches!(code, 36 | 49 | 76) {
            if let Some(hit) = self.panel_focus.clone()
                && self.hits.iter().any(|(t, _)| *t == hit)
            {
                if hit == Hit::Volume {
                    if self.can_mute {
                        self.set_volume(None);
                    } else {
                        self.message("この機器では消音できません。音量を 0 にしてください");
                    }
                } else {
                    self.action(hit, false);
                }
            }
            return;
        }
        if !matches!(code, 48 | tenbar::launcher::BACK_TAB | 123..=126) {
            return;
        }
        let back = matches!(code, tenbar::launcher::BACK_TAB | 123 | 126);
        let n = self.hits.len();
        let mut step = if back { n - 1 } else { 1 };
        if matches!(code, 125 | 126)
            && self.fly == Fly::Actions
            && self.config.quick_expanded
            && self.pop.frame.h >= 574.
            && let Some(i) = self
                .hits
                .iter()
                .position(|(hit, _)| Some(hit) == self.panel_focus.as_ref())
            && i >= n.saturating_sub(12)
        {
            if code == 125 && i + 4 < n {
                step = 4;
            } else if code == 126 && i >= n - 8 {
                step = n - 4;
            }
        }
        let index = self
            .hits
            .iter()
            .position(|(hit, _)| Some(hit) == self.panel_focus.as_ref())
            .map_or(if back { n - 1 } else { 0 }, |i| (i + step) % n);
        self.hot = None;
        self.panel_focus = Some(self.hits[index].0.clone());
        self.draw_popup();
    }
    fn keyboard(&mut self, code: u16) {
        if self.fly == Fly::Start
            && let Some(i) = self.launcher.power
        {
            match code {
                53 => self.action(Hit::Power, false),
                36 | 76 => self.action(Hit::PowerChoice(i), false),
                125 | 126 => {
                    self.launcher.power = Some((i + if code == 125 { 1 } else { 2 }) % 3);
                    self.hot = None;
                    self.launcher.keyboard = true;
                    self.draw_popup();
                }
                _ => {}
            }
            return;
        }
        if self.fly == Fly::Start && self.tile_key(code) {
            return;
        }
        if self.fly == Fly::Network {
            self.wifi_key(code);
            return;
        }
        if self.fly == Fly::Sound && self.mixer_key(code) {
            return;
        }
        if matches!(
            self.fly,
            Fly::Sound | Fly::Actions | Fly::Battery | Fly::Control
        ) {
            self.quick_key(code);
            return;
        }
        if self.fly == Fly::Tray {
            self.indicator_key(code);
            return;
        }
        if self.fly == Fly::Navigate {
            self.navigation_key(code);
            return;
        }

        if self.fly == Fly::Jump {
            self.menu_key(code);
            return;
        }
        match code {
            123..=126 | 48 | tenbar::launcher::BACK_TAB if self.fly == Fly::Start => {
                self.start_key(code)
            }
            48 | tenbar::launcher::BACK_TAB if self.fly == Fly::Search => {
                self.cycle_filter(code != 48)
            }
            123 | 126 if self.fly == Fly::Calendar => self.action(Hit::Month(-1), false),
            124 | 125 if self.fly == Fly::Calendar => self.action(Hit::Month(1), false),
            36 | 76 if self.fly == Fly::Calendar => self.action(Hit::Today, false),
            53 if self.fly == Fly::Search && self.launcher.from_start => {
                self.dismiss();
                self.start()
            }
            53 if self.fly == Fly::Start && (self.launcher.alphabet || self.launcher.rail) => {
                self.launcher.alphabet = false;
                self.launcher.rail = false;
                self.launcher.focus = tenbar::launcher::Focus::Idle;
                self.launcher.keyboard = false;
                self.draw_popup()
            }
            53 => self.dismiss(),
            125 | 126 if self.fly == Fly::View && !self.cards.is_empty() => {
                let (cols, _) =
                    layout::view_grid(self.pop.frame.w, self.pop.frame.h, self.cards.len());
                let count = self.cards.len();
                self.selected = layout::vertical_neighbor(self.selected, count, cols, code == 126);
                self.follow_selection(count);
            }
            123 | 126 => self.step(true),
            124 | 125 | 48 => self.step(false),
            36 | 76 if matches!(self.fly, Fly::Start | Fly::Search) => self.choose_result(),
            36 | 76 => {
                if matches!(self.fly, Fly::Preview | Fly::View) {
                    self.action(Hit::Card(self.selected), false)
                } else if let Some(a) = self.results.get(self.selected) {
                    self.action(Hit::Launch(a.path.clone()), false)
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, key: Key) {
        match key {
            Key::Start => self.start(),
            Key::Search => self.search(),
            Key::Number(i, new) => {
                if i < self.config.pins.len() {
                    self.app_click(i, new, true)
                }
            }
            Key::Step(reverse) => self.navigate(false, reverse),
            Key::Jump(i) => {
                if i < self.config.pins.len()
                    && let Some(a) = self.apps.get(i).cloned()
                {
                    self.app_menu(a, None)
                }
            }
            Key::Last(i) => {
                if i < self.config.pins.len()
                    && let Some(a) = self.apps.get(i).cloned()
                {
                    self.dismiss();
                    if let Some(c) = self.cards_for(&a).first() {
                        self.raise(c)
                    } else {
                        self.action(Hit::Launch(a.path), false)
                    }
                }
            }
            Key::Quick => self.start_menu(),
            Key::Desktop => self.desktop(),
            Key::Settings => self.show_preferences(crate::preferences::Page::Home),
            Key::Tray => self.navigate(true, false),
            Key::Actions => self.activate_item(Item::Actions, false, false),
            Key::View => self.activate_item(Item::View, false, false),
            Key::Calendar => self.activate_item(Item::Clock, false, false),
        }
    }
    pub fn action(&mut self, hit: Hit, new: bool) {
        match hit {
            Hit::EditTiles => self.edit_tiles(),
            Hit::TileTitle(i) => self.rename_group(i),
            Hit::FinishTitle(save) => self.finish_title(save),
            Hit::RemoveTile(i) => self.remove_tile(i),
            Hit::Index(_, path) if self.fly == Fly::Start && self.launcher.edit_tiles => {
                self.command(Command::Pin(path, true))
            }
            Hit::Tile(i, _) if self.fly == Fly::Start && self.launcher.edit_tiles => {
                self.select_tile(i)
            }
            Hit::Launch(path) | Hit::Index(_, path) | Hit::Tile(_, path) => {
                self.dismiss();
                if self.demo {
                    return;
                }
                let app = self.running.iter().find(|a| a.path == path);
                let ok = if !new && let Some(app) = app {
                    mac::activate(app)
                } else {
                    mac::launch(&path, new)
                };
                if !ok {
                    self.message("アプリを開けませんでした")
                }
            }
            Hit::Card(i) => {
                if let Some(c) = self.cards.get(i).cloned() {
                    self.dismiss();
                    self.raise(&c)
                }
            }
            Hit::PreviewSetup(_) | Hit::Access | Hit::Capture | Hit::Input => {
                self.permission_link(hit)
            }
            Hit::Close(i) => {
                let Some(c) = self.cards.get(i).cloned() else {
                    return;
                };
                self.dismiss();
                if let Some(ax) = c.window.and_then(|w| w.ax) {
                    if !ax.close() {
                        self.message("このウィンドウを閉じられませんでした")
                    }
                } else {
                    self.message("ウィンドウを閉じるには「アクセシビリティ」を許可してください")
                }
            }
            Hit::Settings => self.show_preferences(crate::preferences::Page::Taskbar),
            Hit::Preferences(page) => self.show_preferences(page),
            Hit::Indicator(i) => self.open_indicator(i, false),
            Hit::Power if self.fly == Fly::Start => {
                self.launcher.power = self.launcher.power.is_none().then_some(0);
                self.launcher.focus = tenbar::launcher::Focus::Rail(5);
                self.hot = None;
                self.draw_popup();
            }
            Hit::PowerChoice(i) => {
                use crate::power::Dialog;
                if self.fly != Fly::Start || self.launcher.power.is_none() {
                    return;
                }
                let command = match i {
                    0 => Command::Sleep,
                    1 => Command::MacPower(Dialog::ShutDown),
                    2 => Command::MacPower(Dialog::Restart),
                    _ => return,
                };
                self.dismiss();
                self.command(command);
            }
            Hit::Power => self.power_menu(),
            Hit::Tiles(n) => {
                let max = tenbar::launcher::tile_height(
                    self.config.tiles.len(),
                    tenbar::launcher::groups(self.pop.frame.w),
                )
                .saturating_sub(tenbar::launcher::tile_rows(self.pop.frame.h));
                self.launcher.tile_offset = self
                    .launcher
                    .tile_offset
                    .saturating_add_signed(n as isize)
                    .min(max);
                self.draw_popup()
            }
            Hit::Page(n) => self.scroll(n * self.rows() as i32),
            Hit::Month(n) => {
                self.calendar.page(n);
                self.draw_popup()
            }
            Hit::ZoomOut => {
                self.calendar.zoom_out();
                self.draw_popup()
            }
            Hit::PickDate(year, month, day) => {
                self.calendar.pick(self.time, year, month, day);
                self.draw_popup()
            }
            Hit::Today => {
                self.calendar = Default::default();
                self.draw_popup()
            }
            Hit::Toggle(k) => self.option(k),
            Hit::Url(s) => {
                self.dismiss();
                if !self.demo && !mac::open_url(s) {
                    self.message(if s == update::RELEASES {
                        "GitHub の配布ページを開けませんでした"
                    } else {
                        "システム設定を開けませんでした"
                    });
                }
            }
            Hit::Volume | Hit::Brightness => {}
            Hit::Panel(panel) => self.quick_panel(panel),
            Hit::Mixer(action) => self.mixer_action(action),
            Hit::Wifi(action) => self.wifi_action(action),
            Hit::Mute => self.set_volume(None),
            Hit::Outputs => self.output_menu(),
            Hit::Menu(index) => self.menu_click(index),
            Hit::Help => {
                self.dismiss();
                if !self.demo && !mac::guide() {
                    self.message("操作ガイドを開けませんでした")
                }
            }
            Hit::Login => {
                self.dismiss();
                if !self.demo && !mac::toggle_login() {
                    self.message("ログイン項目を登録できませんでした")
                }
            }
            Hit::Quit if self.demo => (),
            Hit::Quit => self.quit(),
            Hit::Dismiss => self.dismiss(),
            Hit::Start => self.start(),
            Hit::Desktop => self.desktop(),
            Hit::Rail => {
                self.launcher.rail = !self.launcher.rail;
                self.draw_popup()
            }
            Hit::Place(name) => {
                self.dismiss();
                if !self.demo && !mac::place(name) {
                    self.message("フォルダーを開けませんでした")
                }
            }
            Hit::Pin(path, tile) => self.command(Command::Pin(path, tile)),
            Hit::Fold => self.fold_added(),
            Hit::Letter(c) => self.letter(c),
            Hit::Category(c) => self.choose_category(c),
            Hit::Inspect(index) => {
                self.selected = index;
                self.draw_popup()
            }
        }
    }
    pub fn restore_windows(&mut self) {
        self.finish_mixer();
        self.mix.shutdown();
        self.work_area.restore();
        if self.showing_desktop() {
            self.restore_desktop()
        }
    }
    pub fn quit(&mut self) {
        self.restore_windows();
        self.dismiss();
        self.bar.hide();
        unsafe {
            let _: () = objc2::msg_send![&*mac::app(),terminate:std::ptr::null::<objc2::runtime::AnyObject>()];
        }
    }
    fn refresh_output(&mut self) -> bool {
        let id = sound::device();
        let can_mute = id.is_some_and(sound::can_mute);
        let capability_changed = can_mute != self.can_mute;
        self.can_mute = can_mute;
        if self.current_output.as_ref().map(|(id, _)| *id) == id {
            return capability_changed;
        }
        if matches!(self.popup_down, Some(Hit::Volume | Hit::Mute)) {
            self.popup_down = None;
        }
        self.current_output =
            id.map(|id| (id, sound::name(id).unwrap_or_else(|| "音声出力".into())));
        true
    }
    fn set_volume(&mut self, value: Option<f32>) {
        if self.demo {
            if let Some((v, mute)) = &mut self.sound {
                if let Some(w) = value {
                    *v = w.clamp(0., 1.)
                } else {
                    *mute = !*mute
                }
            }
        } else {
            // If the output changed while the pointer was down, leave the
            // new route untouched. The next drag must start on its own track.
            if !self.refresh_output()
                && let Some((dev, _)) = &self.current_output
                && !sound::set_at(*dev, value)
            {
                self.message("この出力機器では操作できません。機器側で調整してください");
                return;
            }
            self.sound = sound::read();
        }
        self.draw_bar();
        self.draw_popup()
    }
    fn volume(&mut self, x: f64) {
        if let Some((_, b)) = self.hits.iter().find(|(h, _)| *h == Hit::Volume) {
            self.set_volume(Some(((x - b.x) / b.w) as f32));
        }
    }
    fn pin_drop(&mut self, path: String) {
        let (x, y) = mac::mouse();
        let b = self.bar.frame;
        let target = self.item_at(x - b.x, b.y + b.h - y);
        if self.drop_indicator(&path, target) {
            return;
        }
        let index = match target {
            Some(Item::App(i)) => i,
            _ => self.config.pins.len(),
        };
        self.config.reorder(path, index);
        self.save()
    }
    fn pop_mouse(&mut self, x: f64, y: f64, kind: Pointer, mods: usize) {
        if self.fly == Fly::Start
            && self.launcher.renaming.is_some()
            && !matches!(self.hit_at(x, y), Some(Hit::FinishTitle(_)))
        {
            if matches!(kind, Pointer::Down) {
                self.finish_title(true)
            }
            if matches!(kind, Pointer::Up) {
                self.popup_down = None;
            }
            return;
        }
        if self.fly == Fly::Sound && self.mixer_mouse(x, y, kind) {
            return;
        }
        if self.indicator_pointer(true, x, y, kind) {
            return;
        }
        if self.fly == Fly::Start && self.launcher.power.is_some() {
            if matches!(kind, Pointer::Right | Pointer::Middle)
                || matches!(kind, Pointer::Down) && self.hit_at(x, y).is_none()
            {
                self.popup_down = None;
                self.action(Hit::Power, false);
                return;
            }
            if !matches!(kind, Pointer::Down | Pointer::Up) {
                return;
            }
        } else if self.fly == Fly::Start && self.resize_start(x, y, kind) {
            return;
        }
        let hit = self.hit_at(x, y);
        if self.fly == Fly::View && hit.is_none() && matches!(kind, Pointer::Up) {
            self.dismiss();
            return;
        }
        match kind {
            Pointer::Down => {
                self.panel_focus = None;
                self.popup_down = hit.clone();
                if hit == Some(Hit::Volume) {
                    self.volume(x)
                } else if hit == Some(Hit::Brightness) {
                    self.brightness_at(x)
                }
            }
            Pointer::Drag => {
                if self.popup_down == Some(Hit::Volume) {
                    self.volume(x)
                } else if self.popup_down == Some(Hit::Brightness) {
                    self.brightness_at(x)
                } else if self.fly == Fly::Start
                    && matches!(
                        self.popup_down,
                        Some(Hit::Launch(_) | Hit::Index(_, _) | Hit::Tile(_, _))
                    )
                {
                    self.launcher.drag_target = self.tile_drop(x, y, hit.as_ref());
                    self.draw_popup();
                }
            }
            Pointer::Up => {
                let p = self.pop.frame;
                let (mx, my) = (p.x + x, p.y + p.h - y);
                let down = self.popup_down.take();
                self.launcher.drag_target = None;
                if self.bar.frame.contains(mx, my)
                    && !p.contains(mx, my)
                    && let Some(Hit::Launch(path) | Hit::Index(_, path) | Hit::Tile(_, path)) =
                        &down
                {
                    self.pin_drop(path.clone())
                } else if self.fly == Fly::Start
                    && down != hit
                    && let Some(Hit::Launch(path) | Hit::Index(_, path) | Hit::Tile(_, path)) =
                        &down
                    && let Some(to) = self.tile_drop(x, y, hit.as_ref())
                {
                    if to == self.config.tiles.len() {
                        self.launcher.tile_offset = to + 1;
                    }
                    tenbar::launcher::move_tile(&mut self.config.tiles, path.clone(), to);
                    self.refresh_tiles();
                } else if down == hit
                    && let Some(h) = hit
                {
                    self.action(h, mods & (1 << 17) != 0)
                }
            }
            Pointer::Right => match hit {
                Some(Hit::Launch(path) | Hit::Index(_, path) | Hit::Tile(_, path)) => {
                    let a = self
                        .running
                        .iter()
                        .chain(&self.catalog)
                        .chain(&self.apps)
                        .find(|a| a.path == path)
                        .cloned()
                        .unwrap_or_else(|| App::from_path(&path));
                    self.app_menu(a, None)
                }
                Some(Hit::Card(i) | Hit::Close(i) | Hit::PreviewSetup(i)) => {
                    if let Some(c) = self.cards.get(i).cloned() {
                        self.app_menu(c.app, c.window)
                    }
                }
                _ if self.fly == Fly::Start && x >= tenbar::launcher::GRID => self.edit_tiles(),
                _ => self.settings_menu(),
            },
            Pointer::Middle => match hit {
                Some(Hit::Card(i)) => self.action(Hit::Close(i), false),
                Some(Hit::Launch(path) | Hit::Index(_, path) | Hit::Tile(_, path)) => {
                    self.action(Hit::Launch(path), true)
                }
                _ => {}
            },
            Pointer::Wheel(d) => {
                let step = if d > 0. { -1 } else { 1 };
                match self.fly {
                    Fly::Calendar => self.action(Hit::Month(step), false),
                    Fly::Network => self.wifi_scroll(step),
                    Fly::Jump => self.menu_key(if step > 0 { 125 } else { 126 }),
                    Fly::Start if x >= tenbar::launcher::GRID => {
                        self.action(Hit::Tiles(step), false)
                    }
                    Fly::Start | Fly::Search | Fly::Overflow | Fly::View | Fly::Preview => {
                        self.scroll(step)
                    }
                    _ => {}
                }
            }
        }
    }
    fn bar_mouse(&mut self, x: f64, y: f64, kind: Pointer, mods: usize) {
        if self.hidden && self.covered {
            return;
        }
        if self.indicator_pointer(false, x, y, kind) {
            return;
        }
        let item = self.item_at(x, y);
        match kind {
            Pointer::Down => {
                if self.fly == Fly::Tip {
                    self.dismiss()
                }
                self.down = Some((item.unwrap_or(Item::Overflow), x, y));
                self.draw_bar()
            }
            Pointer::Drag => {
                if let Some((Item::App(i), x0, y0)) = self.down
                    && (x - x0).abs() + (y - y0).abs() > 5.
                    && let Some(app) = self.apps.get(i)
                {
                    let to = match item {
                        Some(Item::App(j)) => {
                            let slot = self.cell(Item::App(j));
                            let past = if self.config.edge.vertical() {
                                y >= slot.y + slot.h / 2.
                            } else {
                                x >= slot.x + slot.w / 2.
                            };
                            j + usize::from(past)
                        }
                        Some(Item::Start | Item::View | Item::Search) => 0,
                        _ => self.apps.len(),
                    };
                    let pins = self.config.pins.len();
                    let to = if i < pins { to.min(pins) } else { to.max(pins) };
                    self.drag = Some((app.path.clone(), to));
                    self.dismiss();
                    self.draw_bar()
                }
            }
            Pointer::Up => {
                let down = self.down.take();
                if let Some((path, to)) = self.drag.take() {
                    if r(0., 0., self.bar.frame.w, self.bar.frame.h).contains(x, y)
                        && !self.drop_indicator(&path, item)
                    {
                        let source = down.map(|d| d.0);
                        if item != source
                            && let Some(Item::App(index)) = source
                        {
                            let pins = self.config.pins.len();
                            if index < pins {
                                let before = to.saturating_sub(usize::from(index < to));
                                self.config.reorder(path, before);
                                self.save()
                            } else {
                                self.running_order.reorder(&mut self.apps, pins, index, to);
                            }
                        }
                    }
                } else if let Some(i) = item
                    && let Some((d, px, py)) = down
                    && i == d
                    && self.item_at(px, py).is_some()
                {
                    self.activate_item(i, mods & (1 << 17) != 0, mods & (1 << 18) != 0);
                } else {
                    self.dismiss()
                }
                self.draw_bar()
            }
            Pointer::Middle => {
                if let Some(Item::App(i)) = item {
                    self.app_click(i, true, false)
                }
            }
            Pointer::Right => match item {
                Some(Item::App(i)) => {
                    if let Some(a) = self.apps.get(i).cloned() {
                        if mods & (1 << 17) != 0 {
                            self.window_menu(a)
                        } else {
                            self.taskbar_app_menu(a)
                        }
                    }
                }
                Some(Item::Start) => self.start_menu(),
                Some(Item::Settings) => self.settings_window_menu(),
                Some(Item::Tray) => self.show_preferences(crate::preferences::Page::Icons),
                _ => self.settings_menu(),
            },
            Pointer::Wheel(d) => {
                if item == Some(Item::Sound)
                    && !self.demo
                    && let Some(dev) = sound::device()
                    && let Some((value, _)) = sound::read_at(dev)
                {
                    sound::set_at(dev, Some(value + d.signum() as f32 * 0.02));
                }
            }
        }
    }
    fn poll_update(&mut self) {
        if self.demo {
            return;
        }
        let (x, y) = mac::mouse();
        let activity = Activity {
            flyout: self.fly != Fly::None || self.extra_action.is_some(),
            settings: self.preferences_busy(),
            audio_adjusted: self.mix.recent_audio(),
            showing_desktop: self.showing_desktop(),
            drag: self.drag.is_some()
                || self.down.is_some()
                || self.popup_down.is_some()
                || self.indicator_held(),
            mouse_down: objc2_app_kit::NSEvent::pressedMouseButtons() != 0,
            keyboard: self.fly == Fly::Navigate
                || self.panel_focus.is_some()
                || self.bar.key()
                || keys::command_held(),
            pointer: pointer_on_bar(self.bar.frame, self.hidden, self.covered, x, y),
        };
        match self
            .updates
            .poll(self.config.auto_update, !self.store.dirty, activity)
        {
            update::Action::None => (),
            update::Action::Refresh => self.refresh_preferences(),
            update::Action::Notice(text) => self.message(&text),
            update::Action::Suspend(reply) => {
                // Keep the old process as a watchdog, but release shortcuts
                // and restore #4's windows before the new one touches them.
                self.restore_windows();
                self.dismiss();
                self.preferences_input(crate::preferences::Input::Suspend);
                self.bar.hide();
                keys::suspend();
                let _ = reply.send(true);
            }
            update::Action::Resume => {
                self.updates.touch();
                self.work_area = Default::default();
                self.run();
                if self.config.setup.open {
                    self.show_setup(tenbar::setup::Open::Resume);
                }
                self.message("更新できませんでした。設定の「更新」を確認してください");
            }
            update::Action::Quit => self.quit(),
        }
    }
    pub fn handle(&mut self, event: Event) {
        if self.updates.suspended {
            if matches!(event, Event::Tick) {
                self.poll_update();
            }
            return;
        }
        match event {
            Event::Tick | Event::Outside | Event::Workspace { .. } | Event::Screens => {}
            Event::Preferences(input) if !input.interaction() => {}
            _ => self.updates.touch(),
        }
        match event {
            Event::DropApp(path) => {
                if !(self.hidden && self.covered) {
                    self.pin_drop(path);
                }
            }
            Event::Workspace { woke } => {
                if woke {
                    self.mix.did_wake();
                }
                self.workspace_dirty = true;
                self.tick()
            }
            Event::Screens => {
                self.work_area.pause();
                self.update_screen(true);
                self.refresh_preferences();
            }
            Event::Tick => {
                self.tick();
                self.check_extras();
                self.poll_setup(Instant::now());
                self.poll_update();
            }
            Event::Key(k) => self.key(k),
            Event::Preferences(input) => self.preferences_input(input),
            Event::Input(c) => self.keyboard(c),
            Event::TaskbarSettings => {
                if self.fly == Fly::Navigate {
                    self.show_preferences(crate::preferences::Page::Taskbar);
                }
            }
            Event::Outside => {
                self.work_area.pause();
                self.clear_indicator_drag();
                self.dismiss();
            }
            Event::Submenu(x, y, kind) => self.child_mouse(x, y, kind),
            Event::Text => {
                if matches!(self.fly, Fly::Start | Fly::Search) && self.launcher.renaming.is_none()
                {
                    let text = if self.search_box().is_some() {
                        self.bar.text()
                    } else {
                        self.pop.text()
                    };
                    self.type_search(text);
                }
            }
            Event::Mouse(pop, x, y, k, m) => {
                if pop {
                    self.pop_mouse(x, y, k, m);
                    if matches!(k, Pointer::Up) && matches!(self.fly, Fly::Start | Fly::Search) {
                        self.show_editor(false)
                    }
                } else {
                    self.bar_mouse(x, y, k, m)
                }
            }
        }
    }
}

/// Integration check of the real capture path. Only the temporary TenBar
/// calendar is selected. No desktop images or user windows are written.
#[cfg(debug_assertions)]
pub fn check_capture() -> Result<(), String> {
    if !windows::screen_access() {
        return Err("screen capture permission unavailable".into());
    }
    let mut state = Bar::new(PathBuf::new(), true);
    state.open(Fly::Calendar, Item::Clock, false);
    state.pop.show(false);
    state.pop.test_level();
    unsafe {
        let runloop: Id = objc2::msg_send![objc2::class!(NSRunLoop), mainRunLoop];
        let date: Id = objc2::msg_send![objc2::class!(NSDate),dateWithTimeIntervalSinceNow:0.16f64];
        let _: () = objc2::msg_send![&*runloop,runUntilDate:&*date];
    }
    let id = state.pop.number();
    let own = windows::list(std::process::id() as i32)
        .into_iter()
        .find(|w| w.id == id)
        .ok_or("the test window was not enumerated as shareable")?;
    let small = check_size(&own, false)?;
    let large = check_size(&own, true)?;
    state.pop.hide();
    if large.0 <= small.0 || large.1 <= small.1 {
        return Err("the detailed preview was not larger".into());
    }
    Ok(())
}
#[cfg(debug_assertions)]
fn check_size(own: &Window, detail: bool) -> Result<(f64, f64), String> {
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let pid = std::process::id() as i32;
    if detail {
        windows::peek(pid, own, tx)
    } else {
        windows::capture(&[(pid, own)], tx);
    }
    loop {
        match rx.try_recv() {
            Ok((_, Err(reason))) => return Err(format!("ScreenCaptureKit: {reason:?}")),
            Ok((n, Ok(img))) => {
                assert_eq!(own.id, n);
                let native = img.ns_image();
                let size: objc2_foundation::NSSize = unsafe { objc2::msg_send![&*native, size] };
                if size.width < 2. || size.height < 2. {
                    return Err("empty preview".into());
                }
                println!(
                    "ScreenCaptureKit → NSImage: {:.0} × {:.0} in {} ms",
                    size.width,
                    size.height,
                    start.elapsed().as_millis()
                );
                return Ok((size.width, size.height));
            }
            Err(mpsc::TryRecvError::Disconnected) => return Err("no image returned".into()),
            Err(_) if start.elapsed().as_secs() > 6 => return Err("capture timed out".into()),
            _ => {}
        }
        unsafe {
            let runloop: Id = objc2::msg_send![objc2::class!(NSRunLoop), mainRunLoop];
            let date: Id =
                objc2::msg_send![objc2::class!(NSDate),dateWithTimeIntervalSinceNow:0.025f64];
            let _: () = objc2::msg_send![&*runloop,runUntilDate:&*date];
        }
    }
}
