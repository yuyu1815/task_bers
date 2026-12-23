//! An independent, non-modal Settings panel. Only allocate it on first use.
//! Settings and context menus both use the bar's normal commands and storage.
#[cfg(debug_assertions)]
pub(crate) mod checks;
mod pages;
mod setup;
mod view;
use crate::{
    Pointer, mac,
    menu::Command,
    panel::Panel,
    ui::{Bar, Hit, OptionKey},
    windows::{self, extras},
};
use pages::{Kind, Row};
use std::sync::mpsc::TryRecvError;
use tenbar::{
    layout::{Rect, r},
    setup::{Checklist, Open, Step},
    tray::{self, Source},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Colors,
    Start,
    Taskbar,
    Area,
    Preview,
    Keys,
    Access,
    Setup,
    Update,
    Icons,
    System,
    Extras,
}
impl Page {
    const SIDE: [Self; 8] = [
        Self::Colors,
        Self::Start,
        Self::Taskbar,
        Self::Area,
        Self::Preview,
        Self::Keys,
        Self::Access,
        Self::Update,
    ];
    fn info(self) -> (&'static str, &'static str, &'static str) {
        use Page::*;
        match self {
            Home => ("ホーム", "home", "設定のホーム"),
            Colors => ("色", "paint", "ライト テーマ、透明効果"),
            Start => ("スタート", "tiles", "検索、最近追加されたもの"),
            Taskbar => ("タスク バー", "taskbar", "位置、表示、ボタンのサイズ"),
            Area => ("通知領域", "tray", "システム トレイ、時計、メニュー"),
            Preview => ("プレビュー", "view", "サムネイル、デスクトップ"),
            Keys => ("Windows キー", "keyboard", "単押し、ショートカット"),
            Access => ("アクセス許可", "lock", "入力監視、画面収録、自動起動"),
            Setup => ("はじめの設定", "settings", "初期設定、権限、Dock"),
            Update => ("更新", "restart", "自動更新、バージョンの確認"),
            Icons => (
                "タスク バーに表示するアイコンを選択します",
                "tray",
                "時計の横と隠し領域",
            ),
            System => (
                "システム アイコンのオン/オフの切り替え",
                "settings",
                "通知領域から取り除く",
            ),
            Extras => ("Mac のメニューバーから追加", "add", "常駐アプリの項目"),
        }
    }
    fn detail(self) -> bool {
        matches!(
            self,
            Self::Icons | Self::System | Self::Extras | Self::Setup
        )
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Mouse(f64, f64, Pointer),
    Move(f64, f64),
    Key(u16),
    FieldKey(u16),
    Resize,
    Focus,
    Blur,
    WindowGesture,
    Zoom,
    Close,
    Suspend,
    Text,
    Search,
    Press(Target, u64),
    Scroll(f64, u64),
}

impl Input {
    pub(crate) fn interaction(self) -> bool {
        !matches!(
            self,
            Self::Move(..) | Self::Focus | Self::Blur | Self::Resize | Self::Suspend
        )
    }

    fn observe(self, checklist: &mut Checklist) {
        if self.interaction() {
            checklist.unattended = false;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Back,
    Minimize,
    Zoom,
    Close,
    Search,
    Clear,
    Page(Page),
    Side,
    Item(usize),
    Action(usize, usize),
    Finish,
    Pick(usize),
    Up(usize),
    Down(usize),
    Remove(usize),
    Scroll,
}
#[derive(Clone)]
enum Operation {
    Go(Page),
    Run(Command),
    All,
    Enabled(usize),
    Visible(usize),
    Insert(Source),
    Refresh,
    AutoUpdate,
    CheckUpdate,
    ApplyUpdate,
}

#[derive(Clone, Copy)]
struct DropDown {
    row: usize,
    selected: usize,
    first: usize,
}
pub struct Preferences {
    panel: Panel,
    shown: bool,
    page: Page,
    previous: Vec<(Page, f64)>,
    restored: Option<Rect>,
    filter: String,
    rows: Vec<Row>,
    dropdown: Option<DropDown>,
    targets: Vec<(Target, Rect)>,
    reading: Vec<crate::panel::Node>,
    focus: Option<Target>,
    hot: Option<Target>,
    down: Option<Target>,
    scroll: f64,
    max_scroll: f64,
    sidebar_scroll: f64,
    sidebar_max: f64,
    scroll_grab: Option<f64>,
    compact_open: bool,
    // Only explicitly requested menu-bar discovery populates this list.
    extras: Vec<Source>,
    scan_result: Option<extras::Pending>,
    icons: std::collections::HashMap<String, mac::Id>,
    note: String,
    checklist: Checklist,
    upgrade: bool,
}
impl Preferences {
    fn new() -> Self {
        Self {
            panel: Panel::preferences(),
            shown: false,
            page: Page::Taskbar,
            previous: vec![],
            restored: None,
            filter: String::new(),
            rows: vec![],
            dropdown: None,
            targets: vec![],
            reading: vec![],
            focus: None,
            hot: None,
            down: None,
            scroll: 0.,
            max_scroll: 0.,
            sidebar_scroll: 0.,
            sidebar_max: 0.,
            scroll_grab: None,
            compact_open: false,
            extras: vec![],
            scan_result: None,
            icons: Default::default(),
            note: String::new(),
            checklist: Checklist::default(),
            upgrade: false,
        }
    }
    fn initial(b: &Bar) -> Rect {
        let f = Self::workarea(b);
        let w = (f.w - 56.).clamp(540., 1024.);
        let h = (f.h - 52.).clamp(400., 762.);
        f.center(w, h)
    }
    fn workarea(b: &Bar) -> Rect {
        let mut s = b.screen;
        let bar = tenbar::layout::frame(&b.config, s, false);
        use tenbar::model::Edge;
        match b.config.edge {
            Edge::Bottom => {
                s.y += bar.h;
                s.h -= bar.h;
            }
            Edge::Left => {
                s.x += bar.w;
                s.w -= bar.w;
            }
            Edge::Top => s.h -= bar.h,
            Edge::Right => s.w -= bar.w,
        }
        s
    }
    fn refresh(&mut self, b: &Bar) {
        let rows = self.content(b);
        if self.page == Page::Setup {
            self.remap_setup_actions(&rows);
        }
        if rows.len() != self.rows.len() {
            self.down = None;
            self.dropdown = None;
            self.focus = None;
            self.hot = None;
            if b.store.dirty {
                self.scroll = 0.;
            }
        }
        self.rows = rows;
        if self.page == Page::Setup {
            self.keep_setup_focus(b);
        }
        self.draw(b);
    }
    fn visit(&mut self, b: &Bar, page: Page, remember: bool) {
        if remember && page != self.page && self.page != Page::Setup {
            self.previous.push((self.page, self.scroll));
            if self.previous.len() > 32 {
                self.previous.remove(0);
            }
        }
        if page != Page::Extras {
            self.scan_result = None;
        }
        self.page = page;
        self.scroll = 0.;
        self.filter.clear();
        self.panel.clear_filter();
        self.dropdown = None;
        self.compact_open = false;
        self.focus = None;
        self.hot = None;
        self.down = None;
        self.note.clear();
        self.refresh(b);
        if !b.demo {
            self.panel.filter_focus(false);
        }
    }
    fn back(&mut self, b: &Bar) {
        if self.dropdown.take().is_some() || self.compact_open {
            self.compact_open = false;
            self.draw(b);
        } else if !self.filter.is_empty() {
            self.visit(b, self.page, false);
        } else if self.page == Page::Setup {
            self.visit(b, Page::Access, false);
        } else if let Some((page, scroll)) = self.previous.pop() {
            self.visit(b, page, false);
            self.scroll = scroll;
            self.draw(b);
        } else if self.page.detail() {
            self.visit(b, Page::Area, false);
        } else {
            self.close();
        }
    }
    fn scan(&mut self, b: &mut Bar) {
        if b.demo || !b.ax || !windows::trusted() || self.scan_result.is_some() {
            return;
        }
        self.note.clear();
        self.scan_result = Some(b.extra_links.discover());
        self.refresh(b);
    }
    fn poll(&mut self, b: &Bar) {
        if !b.ax {
            self.scan_result = None;
            self.extras.clear();
            self.note.clear();
            return;
        }
        let Some(result) = self
            .scan_result
            .as_ref()
            .map(|task| task.results.try_recv())
        else {
            return;
        };
        match result {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.note = "一覧を取得できませんでした。もう一度お試しください。".into()
            }
            Ok(scan) => {
                self.extras = scan.choices;
                self.note = if scan.incomplete {
                    "時間内に確認できた項目だけを表示しています。".into()
                } else if self.extras.is_empty() {
                    "対応する項目が見つかりません。常駐アプリを起動して再度お試しください。".into()
                } else {
                    format!("{} 件の項目が見つかりました。", self.extras.len())
                };
            }
        }
        self.scan_result = None;
        if self.shown && self.page == Page::Extras {
            self.refresh(b);
        }
    }
    fn close(&mut self) {
        self.shown = false;
        self.icons.clear();
        self.extras.clear();
        self.scan_result = None;
        self.rows.clear();
        self.targets.clear();
        self.panel.clear_filter();
        self.panel.hide();
    }
    fn zoom(&mut self, b: &Bar) {
        self.panel.refresh_frame();
        let frame = if let Some(frame) = self.restored.take() {
            frame
        } else {
            self.restored = Some(self.panel.frame);
            Self::workarea(b)
        };
        self.panel.set(frame);
        self.draw(b);
    }
    fn run(&mut self, b: &mut Bar, op: Operation) {
        // This panel is temporarily borrowed out of Bar during dispatch.
        // A nested show_preferences would allocate a second, lost panel.
        if let Operation::Run(Command::Action(ref hit)) = op
            && let Some(permission) = hit.permission()
        {
            if b.granted(permission) {
                b.permission_button(permission);
            } else {
                self.begin_setup(b, Open::Manual(Some(Step::Permission(permission))));
            }
            return;
        }
        let c = &mut b.config;
        match op {
            Operation::Go(Page::Setup) => {
                self.begin_setup(b, Open::Manual(None));
                return;
            }
            Operation::Go(p) => {
                self.visit(b, p, true);
                return;
            }
            Operation::Run(cmd) => {
                b.command(cmd);
                if !b.demo {
                    b.login = mac::login_status();
                }
                self.refresh(b);
                return;
            }
            Operation::All => c.tray_all = !c.tray_all,
            Operation::Enabled(i) => {
                if let Some(e) = c.tray.get_mut(i) {
                    e.enabled = !e.enabled
                }
            }
            Operation::Visible(i) => {
                if let Some(e) = c.tray.get_mut(i)
                    && e.enabled
                    && !c.tray_all
                {
                    e.visible = !e.visible;
                    if e.visible {
                        tray::reveal(c, i, b.bar.frame);
                    }
                }
            }
            Operation::Insert(src) => {
                if let Some(i) = c.tray.iter().position(|e| e.source.same(&src)) {
                    if c.tray[i].source.current(&src) {
                        c.tray.remove(i);
                    } else {
                        c.tray[i].source = src;
                    }
                } else {
                    let index = tray::insert(c, src, true);
                    tray::reveal(c, index, b.bar.frame);
                }
            }
            Operation::Refresh => {
                self.scan(b);
                return;
            }
            Operation::AutoUpdate => {
                c.auto_update = !c.auto_update;
                b.updates.automatic(c.auto_update);
                b.persist();
                self.refresh(b);
                return;
            }
            Operation::CheckUpdate => {
                b.updates.check();
                self.visit(b, Page::Update, true);
                return;
            }
            Operation::ApplyUpdate => {
                if b.store.dirty {
                    b.persist();
                }
                if !b.store.dirty {
                    b.updates.apply(false);
                }
                self.refresh(b);
                return;
            }
        }
        b.save();
        self.refresh(b)
    }
}

impl Bar {
    pub fn open_extra(&mut self, source: Source, menu: bool) {
        if self.demo {
            return;
        }
        if self.ax && !windows::trusted() {
            self.observe_access(false);
        }
        if !self.ax || source.temporary() && source.binding() == 0 {
            self.show_preferences(Page::Extras);
        } else if self.extra_action.is_none() {
            self.extra_action = Some(self.extra_links.perform(source, menu));
        }
    }
    pub fn check_extras(&mut self) {
        if self
            .preferences
            .as_ref()
            .is_some_and(|p| p.scan_result.is_some() || !self.ax && !p.extras.is_empty())
            && let Some(mut p) = self.preferences.take()
        {
            p.poll(self);
            self.preferences = Some(p);
        }
        let Some(result) = self.extra_action.as_ref().map(|r| r.try_recv()) else {
            return;
        };
        let answer = match result {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("上部の項目を確認できませんでした"),
            Ok(result) => result,
        };
        self.extra_action = None;
        if let Err(message) = answer
            && self.fly == crate::ui::Fly::None
        {
            self.message(message);
        }
    }
    pub fn show_preferences(&mut self, page: Page) {
        self.present_preferences(page, Open::Manual(None))
    }
    pub(crate) fn show_setup(&mut self, mode: Open) {
        self.present_preferences(Page::Setup, mode)
    }
    fn present_preferences(&mut self, page: Page, mode: Open) {
        self.dismiss();
        if !self.demo {
            self.login = mac::login_status();
        }
        let mut p = self
            .preferences
            .take()
            .unwrap_or_else(|| Box::new(Preferences::new()));
        if !p.shown {
            p.panel.set(Preferences::initial(self));
            p.restored = None;
        }
        p.previous.clear();
        if p.shown && p.page == Page::Setup && page != Page::Setup {
            self.finish_setup(false);
        }
        p.shown = true;
        if page == Page::Setup {
            p.begin_setup(self, mode);
        } else {
            p.visit(self, page, false);
        }
        if !self.demo {
            p.panel.show(mode.focus());
        }
        self.preferences = Some(p);
        self.update_settings_task();
    }
    fn update_settings_task(&mut self) {
        let next = self
            .preferences
            .as_ref()
            .filter(|p| p.shown)
            .map(|p| p.panel.key());
        if self.settings_task != next {
            let changed = self.settings_task.is_some() != next.is_some();
            self.settings_task = next;
            if changed {
                self.refresh_tasks();
                if next.is_none() && self.hover == Some(tenbar::layout::Item::Settings) {
                    self.hover = None;
                }
            }
            self.draw_bar();
        }
    }
    pub fn toggle_preferences(&mut self) {
        self.dismiss();
        if let Some(p) = self.preferences.as_mut().filter(|p| p.shown)
            && !self.demo
        {
            p.checklist.unattended = false;
            if p.panel.key() {
                p.panel.minimize();
            } else {
                p.panel.show(true);
            }
            self.update_settings_task();
        }
    }
    pub fn indicator_settings_open(&self) -> bool {
        self.preferences
            .as_ref()
            .is_some_and(|p| p.shown && p.page == Page::Icons)
    }
    pub fn preferences_open(&self) -> bool {
        self.preferences.as_ref().is_some_and(|p| p.shown)
    }
    pub(crate) fn preferences_busy(&self) -> bool {
        self.preferences
            .as_ref()
            .is_some_and(|p| p.shown && (p.page != Page::Setup || !p.checklist.unattended))
    }
    pub fn refresh_preferences(&mut self) {
        if let Some(mut p) = self.preferences.take() {
            if p.shown {
                p.refresh(self);
            }
            self.preferences = Some(p);
        }
    }
    pub fn preferences_input(&mut self, input: Input) {
        if let Some(mut p) = self.preferences.take() {
            if p.shown {
                if matches!(input, Input::Mouse(_, _, Pointer::Down)) {
                    self.dismiss();
                }
                let setup = p.page == Page::Setup;
                p.input(self, input);
                // The replacement resumes the saved open checklist. Only a
                // user close or navigation away records the skipped steps.
                if setup && !matches!(input, Input::Suspend) && (!p.shown || p.page != Page::Setup)
                {
                    self.finish_setup(!p.shown);
                }
                if !p.shown {
                    self.extra_links.keep(&self.config.tray);
                }
            }
            self.preferences = Some(p);
            self.update_settings_task();
        }
    }
}

impl Preferences {
    fn hit(&self, x: f64, y: f64) -> Option<Target> {
        self.targets
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|(t, _)| *t)
    }
    fn perform(&mut self, b: &mut Bar, target: Target) {
        match target {
            Target::Back
                if self.previous.is_empty()
                    && self.filter.is_empty()
                    && !self.page.detail()
                    && !self.compact_open
                    && self.dropdown.is_none() =>
            {
                self.visit(b, Page::Home, false)
            }
            Target::Back => self.back(b),
            Target::Close | Target::Finish => self.close(),
            Target::Action(i, j) => self.setup_action(b, i, j),
            Target::Minimize => {
                if !b.demo {
                    self.panel.minimize()
                }
            }
            Target::Zoom => self.zoom(b),
            Target::Page(page) => self.visit(b, page, true),
            Target::Side => {
                self.compact_open = !self.compact_open;
                self.draw(b)
            }
            Target::Search => {
                self.dropdown = None;
                self.focus = None;
                if self.narrow() && !self.page.detail() {
                    self.compact_open = true;
                }
                self.draw(b);
                if !b.demo {
                    self.panel.filter_focus(true);
                }
            }
            Target::Clear => {
                self.visit(b, self.page, false);
                self.perform(b, Target::Search);
            }
            Target::Item(i) => {
                let Some(row) = self.rows.get(i) else { return };
                if row.disabled {
                    return;
                }
                if let Kind::Step(ref step) = row.kind {
                    let saved = b.config.setup.clone();
                    self.checklist.select(step.id, &mut b.config.setup);
                    if saved != b.config.setup {
                        b.persist();
                    }
                    self.focus_setup(b);
                } else if let Kind::Choice(_, selected) = row.kind {
                    self.dropdown = Some(DropDown {
                        row: i,
                        selected,
                        first: 0,
                    });
                    self.focus = Some(target);
                    self.draw(b);
                } else if let Some(op) = row.operation() {
                    self.run(b, op);
                }
            }
            Target::Pick(j) => {
                if let Some(menu) = self.dropdown.take()
                    && let Some(Row {
                        kind: Kind::Choice(list, _),
                        ..
                    }) = self.rows.get(menu.row)
                    && let Some((_, cmd)) = list.get(j)
                {
                    self.run(b, Operation::Run(cmd.clone()));
                }
            }
            Target::Up(i) | Target::Down(i) | Target::Remove(i) => {
                let list = &mut b.config.tray;
                if i >= list.len() {
                    return;
                }
                match target {
                    Target::Up(_) if i > 0 => list.swap(i, i - 1),
                    Target::Down(_) if i + 1 < list.len() => list.swap(i, i + 1),
                    Target::Remove(_) if list[i].source.app_path().is_some() => {
                        list.remove(i);
                    }
                    _ => return,
                }
                self.focus = None;
                self.hot = None;
                b.save();
                self.refresh(b);
            }
            Target::Scroll => (),
        }
    }
    fn scroll_by(&mut self, b: &Bar, delta: f64) {
        self.scroll = (self.scroll + delta).clamp(0., self.max_scroll);
        self.focus = None;
        self.down = None;
        self.hot = None;
        self.draw(b)
    }
    fn move_focus(&mut self, b: &Bar, back: bool, from_field: bool) {
        let mut choices = vec![];
        let overlay = self.compact_open && self.narrow() && self.side_width() > 0.;
        if !from_field && self.side_width() > 0. {
            choices.push(Target::Page(Page::Home));
            choices.extend(Page::SIDE.map(Target::Page));
        }
        if self.page == Page::Home && self.filter.trim().is_empty() {
            choices.extend(view::homes().map(Target::Page))
        } else if !overlay {
            if !from_field && self.narrow() && !self.page.detail() {
                choices.push(Target::Side);
            }
            if !from_field && self.page.detail() {
                if self.page == Page::Setup {
                    choices.extend([Target::Back, Target::Minimize, Target::Zoom, Target::Close]);
                }
                choices.push(Target::Page(Page::Home));
            }
            for (i, row) in self.rows.iter().enumerate() {
                if row.active() {
                    choices.push(Target::Item(i));
                    if let Kind::Step(ref step) = row.kind {
                        choices.extend((0..step.actions.len()).map(|j| Target::Action(i, j)));
                    }
                }
                if let Kind::Indicator {
                    index: Some(k),
                    ref icon,
                    ..
                } = row.kind
                {
                    if k > 0 {
                        choices.push(Target::Up(k))
                    }
                    if k + 1 < b.config.tray.len() {
                        choices.push(Target::Down(k))
                    }
                    if icon.app_path().is_some() {
                        choices.push(Target::Remove(k))
                    }
                }
            }
            if self.page == Page::Setup {
                choices.push(Target::Finish);
            }
        }
        let len = choices.len();
        if len == 0 {
            self.draw(b);
            return;
        }
        let i = self
            .focus
            .and_then(|f| choices.iter().position(|&t| t == f))
            .map_or(if back { len - 1 } else { 0 }, |i| {
                (i + if back { len - 1 } else { 1 }) % len
            });
        self.focus = Some(choices[i]);
        self.hot = None;
        self.ensure_focus(b, choices[i]);
        self.draw(b)
    }
    fn key(&mut self, b: &mut Bar, code: u16, field: bool) {
        if code == 53 {
            if self.page == Page::Setup {
                self.close();
            } else {
                self.back(b);
            }
            return;
        }
        let reverse = matches!(code, 123 | 126 | tenbar::launcher::BACK_TAB);
        let direction = matches!(code, 123..=126 | 48 | tenbar::launcher::BACK_TAB);
        let enter = matches!(code, 36 | 76 | 49);
        if let Some(ref mut menu) = self.dropdown {
            if let Some(Row {
                kind: Kind::Choice(list, _),
                ..
            }) = self.rows.get(menu.row)
            {
                let n = list.len();
                if direction {
                    menu.selected = (menu.selected + if reverse { n - 1 } else { 1 }) % n;
                }
                if enter {
                    let j = menu.selected;
                    self.perform(b, Target::Pick(j));
                    return;
                }
                self.draw(b);
            }
            return;
        }
        if field && (direction || enter) {
            if !b.demo {
                self.panel.filter_focus(false);
            }
            self.compact_open = false;
            self.focus = None;
            // Leaving the editor never applies a preference, even if
            // the only search result is a switch (such as login at startup).
            self.move_focus(b, reverse, true);
            return;
        }
        if direction {
            self.move_focus(b, reverse, false);
        } else if enter
            && let Some(t) = self.focus
            && self.targets.iter().any(|(visible, _)| *visible == t)
        {
            self.perform(b, t);
        } else if code == 116 || code == 121 {
            self.scroll_by(
                b,
                (self.panel.frame.h - 158.) * if code == 116 { -1. } else { 1. },
            );
        } else if code == 115 || code == 119 {
            self.scroll_by(
                b,
                if code == 115 {
                    -self.max_scroll
                } else {
                    self.max_scroll
                },
            );
        }
    }
    fn input(&mut self, b: &mut Bar, input: Input) {
        input.observe(&mut self.checklist);
        match input {
            Input::Scroll(direction, generation) => {
                if self.page == Page::Setup && self.panel.current_accessibility(generation) {
                    self.scroll_by(b, direction * 108.);
                }
            }
            Input::Press(target, generation) => {
                if self.page == Page::Setup
                    && self.panel.current_accessibility(generation)
                    && self.targets.iter().any(|(t, _)| *t == target)
                {
                    self.perform(b, target);
                }
            }
            Input::Close | Input::Suspend => self.close(),
            Input::Key(code) => self.key(b, code, false),
            Input::FieldKey(code) => self.key(b, code, true),
            Input::Zoom => self.zoom(b),
            Input::Focus | Input::WindowGesture => {}
            Input::Blur => {
                self.down = None;
                self.hot = None;
                self.scroll_grab = None;
                self.dropdown = None;
                self.draw(b);
            }
            Input::Resize => {
                self.panel.refresh_frame();
                if !self.narrow() {
                    self.compact_open = false;
                }
                self.dropdown = None;
                if self.page == Page::Setup {
                    self.keep_setup_focus(b);
                }
                self.draw(b);
            }
            Input::Text => {
                self.filter = self.panel.text();
                if self.narrow() && self.page == Page::Home {
                    self.compact_open = !self.filter.trim().is_empty();
                }
                self.dropdown = None;
                self.scroll = 0.;
                self.focus = None;
                self.hot = None;
                self.refresh(b);
            }
            Input::Search => {
                if self.page.detail() {
                    self.visit(b, Page::Taskbar, true);
                }
                self.perform(b, Target::Search);
            }
            Input::Move(x, y) => {
                let t = self.hit(x, y);
                if self.hot != t {
                    self.hot = t;
                    self.draw(b);
                }
            }
            Input::Mouse(x, y, kind) => {
                let t = self.hit(x, y);
                match kind {
                    Pointer::Wheel(delta) => {
                        if self.dropdown.is_some() {
                            self.key(b, if delta > 0. { 126 } else { 125 }, false);
                        } else if self.side_width() > 0.
                            && (x < self.side_width() || self.compact_open)
                        {
                            self.focus = None;
                            self.sidebar_scroll =
                                (self.sidebar_scroll - delta).clamp(0., self.sidebar_max);
                            self.draw(b);
                        } else {
                            self.scroll_by(b, -delta);
                        }
                    }
                    Pointer::Down => {
                        self.down = None;
                        if !b.demo {
                            self.panel.filter_focus(false);
                        }
                        self.focus = None;
                        if self.dropdown.is_some() && !matches!(t, Some(Target::Pick(_))) {
                            self.dropdown = None;
                            self.draw(b);
                            return;
                        }
                        if self.compact_open
                            && self.side_width() > 0.
                            && x >= self.side_width()
                            && y > 32.
                        {
                            self.compact_open = false;
                            self.draw(b);
                            return;
                        }
                        if t == Some(Target::Scroll) {
                            let (thumb, travel) = self.thumb();
                            self.scroll_grab = Some(if thumb.contains(x.min(thumb.x + 1.), y) {
                                y - thumb.y
                            } else {
                                thumb.h / 2.
                            });
                            self.drag_scroll(b, y, travel);
                        }
                        self.down = t;
                        self.hot = t;
                        self.draw(b);
                    }
                    Pointer::Drag => {
                        if self.scroll_grab.is_some() {
                            let (_, travel) = self.thumb();
                            self.drag_scroll(b, y, travel)
                        }
                    }
                    Pointer::Up => {
                        self.scroll_grab = None;
                        if let Some(pressed) = self.down.take()
                            && t == Some(pressed)
                        {
                            self.perform(b, pressed);
                        } else {
                            self.draw(b)
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    fn drag_scroll(&mut self, b: &Bar, y: f64, travel: f64) {
        if let Some(offset) = self.scroll_grab
            && travel > 0.
        {
            self.scroll = ((y - 100. - offset) / travel).clamp(0., 1.) * self.max_scroll;
            self.draw(b);
        }
    }
}

#[test]
fn automatic_setup_is_idle_until_a_deliberate_action() {
    use tenbar::{
        model::Setup,
        setup::{ACCESS, Facts},
    };
    for mode in [
        Open::Fresh,
        Open::Upgrade,
        Open::Resume,
        Open::Revoked(ACCESS),
        Open::SetupRestart,
        Open::Manual(None),
    ] {
        let mut saved = Setup::default();
        let mut checklist = Checklist::begin(Facts::default(), &mut saved, mode);
        for event in [
            Input::Suspend,
            Input::Focus,
            Input::Move(1., 1.),
            Input::Resize,
            Input::Blur,
        ] {
            event.observe(&mut checklist);
            assert_eq!(checklist.unattended, !matches!(mode, Open::Manual(_)));
        }
        for event in [
            Input::WindowGesture,
            Input::Zoom,
            Input::Key(48),
            Input::Mouse(1., 1., Pointer::Down),
            Input::Mouse(1., 1., Pointer::Wheel(1.)),
            Input::Press(Target::Finish, 1),
            Input::Scroll(1., 1),
        ] {
            let mut list = Checklist::begin(Facts::default(), &mut saved, mode);
            event.observe(&mut list);
            Input::Blur.observe(&mut list);
            assert!(!list.unattended);
        }
    }
}
