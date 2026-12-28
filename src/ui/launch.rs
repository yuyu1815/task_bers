//! Start and Search share the system field editor, even while entering marked
//! Japanese text. Only the menu content changes when typing starts.
use super::{Bar, Fly, Hit};
use crate::{
    mac, menu,
    paint::{BLUE, Scene, Theme, WHITE},
};
use std::time::{Duration, Instant};
use tenbar::{
    launcher::{self, Focus, GRID, HEADINGS, RAIL, ROW, Row},
    layout::{Item, Rect, r},
    model::{self, App},
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    #[default]
    All,
    Apps,
    Places,
    Settings,
}
impl Category {
    fn label(self) -> &'static str {
        match self {
            Self::All => "すべて",
            Self::Apps => "アプリ",
            Self::Places => "フォルダー",
            Self::Settings => "設定",
        }
    }
}

#[derive(Clone)]
struct Entry {
    name: String,
    section: Category,
    action: Hit,
    glyph: &'static str,
}
impl Entry {
    fn app(a: &App) -> Self {
        Self {
            name: a.name.clone(),
            section: Category::Apps,
            action: Hit::Launch(a.path.clone()),
            glyph: "",
        }
    }
    fn icon(&self, bar: &mut Bar, s: &mut Scene, b: Rect, t: &Theme) {
        if let Hit::Launch(path) = &self.action {
            s.image(b, bar.icon(path))
        } else {
            s.glyph(self.glyph, b.inset(b.w * 0.17), t.fg)
        }
    }
}

#[derive(Default)]
pub struct Launcher {
    pub index: Vec<Row>,
    added: Option<Vec<usize>>,
    expanded: bool,
    pub alphabet: bool,
    letter_focus: Option<char>,
    // Extra app paths already known to the user, outside the system catalog.
    custom: Vec<App>,
    pub rail: bool,
    rail_since: Option<Instant>,
    pub keyboard: bool,
    pub focus: Focus,
    pub category: Category,
    pub from_start: bool,
    pub power: Option<usize>,
    pub drag_target: Option<usize>,
    pub tile_offset: usize,
    pub edit_tiles: bool,
    pub moving_tile: Option<usize>,
    pub renaming: Option<usize>,
    sizing: Option<(bool, bool)>,
    pub recent: Vec<String>,
    found: Vec<Entry>,
    pub top: usize,
}

impl Bar {
    pub(super) fn note_active(&mut self, pid: i32) {
        if let Some(a) = self.running.iter().find(|a| a.pid == pid) {
            self.last_pid.insert(a.path.clone(), pid);
            self.launcher.recent.retain(|p| *p != a.path);
            self.launcher.recent.insert(0, a.path.clone());
            self.launcher.recent.truncate(6);
        }
    }
    pub(super) fn prepare_launcher(&mut self) -> (f64, f64) {
        if self.scanned.elapsed().as_secs() >= 60 && !self.demo {
            self.catalog = mac::catalog();
            self.launcher.added = None;
            self.scanned = Instant::now();
        }
        let mut seen: std::collections::HashSet<_> =
            self.catalog.iter().map(|a| a.path.as_str()).collect();
        let mut custom = Vec::new();
        for a in self.apps.iter().chain(&self.running) {
            if seen.insert(&a.path) {
                custom.push(a.clone());
            }
        }
        for path in self
            .config
            .tiles
            .iter()
            .map(String::as_str)
            .chain(self.config.tray.iter().filter_map(|e| e.source.app_path()))
        {
            if seen.insert(path) {
                custom.push(App::from_path(path));
            }
        }
        let recent = std::mem::take(&mut self.launcher.recent);
        self.launcher = Launcher {
            custom,
            recent,
            added: self.launcher.added.take(),
            ..Launcher::default()
        };
        self.query.clear();
        if self.fly == Fly::Start {
            if self.config.show_added && self.launcher.added.is_none() {
                self.launcher.added = Some(if self.demo {
                    ["Calculator", "Maps", "Photos", "Calendar"]
                        .into_iter()
                        .filter_map(|name| {
                            self.catalog
                                .iter()
                                .position(|a| a.path.ends_with(&format!("/{name}.app")))
                        })
                        .collect()
                } else {
                    mac::recently_added(&self.catalog)
                });
            }
            self.rebuild_index();
            self.start_size()
        } else {
            self.find();
            (818., 668.)
        }
    }
    fn available_space(&self) -> (f64, f64) {
        if self.config.edge.vertical() {
            (self.screen.w - self.bar.frame.w, self.screen.h)
        } else {
            (self.screen.w, self.screen.h - self.bar.frame.h)
        }
    }
    pub(super) fn start_size(&self) -> (f64, f64) {
        let (w, h) = self.available_space();
        launcher::start_dimensions(&self.config, w, h)
    }
    pub(super) fn start_grips(&self) -> [Option<Rect>; 2] {
        use tenbar::model::Edge;
        let (w, h) = (self.pop.frame.w, self.pop.frame.h);
        let gx = if self.config.edge == Edge::Right {
            0.
        } else {
            w - 5.
        };
        let gy = if self.config.edge == Edge::Bottom {
            0.
        } else {
            h - 5.
        };
        let can_widen =
            self.config.tiles.len() > 6 && launcher::groups(self.available_space().0) > 1;
        [
            can_widen.then_some(r(gx, 0., 5., h)),
            Some(r(0., gy, w, 5.)),
        ]
    }
    pub(super) fn resize_start(&mut self, x: f64, y: f64, kind: crate::Pointer) -> bool {
        use crate::Pointer;
        use tenbar::model::Edge;
        if matches!(kind, Pointer::Down) {
            let [across, up] = self
                .start_grips()
                .map(|g| g.is_some_and(|b| b.contains(x, y)));
            self.launcher.sizing = (across || up).then_some((across, up));
        }
        let Some((across, up)) = self.launcher.sizing else {
            return false;
        };
        if matches!(kind, Pointer::Up) {
            self.launcher.sizing = None;
            self.persist();
        } else if matches!(kind, Pointer::Drag) {
            let (aw, ah) = self.available_space();
            let old = (self.pop.frame.w, self.pop.frame.h);
            if across {
                let width = if self.config.edge == Edge::Right {
                    old.0 - x
                } else {
                    x
                };
                let limit = launcher::groups(aw)
                    .min(self.config.tiles.len().div_ceil(6))
                    .max(1);
                self.config.start_groups = ((width / GRID).round() as usize)
                    .saturating_sub(1)
                    .clamp(1, limit.min(255)) as u8;
            }
            if up {
                let height = if self.config.edge == Edge::Bottom {
                    old.1 - y
                } else {
                    y
                };
                self.config.start_height = height.round().clamp(304., ah.max(304.)) as u16;
            }
            let (w, h) = self.start_size();
            if old != (w, h) {
                self.launcher.focus = Focus::Idle;
                self.launcher.keyboard = false;
                self.launcher.rail = false;
                self.launcher.tile_offset = 0;
                self.position(w, h);
                self.offset = self
                    .offset
                    .min(self.launch_length().saturating_sub(self.rows()));
                self.show_editor(false);
                self.draw_popup();
            }
        }
        true
    }
    fn rebuild_index(&mut self) {
        let added = if self.config.show_added {
            self.launcher.added.as_deref().unwrap_or_default()
        } else {
            &[]
        };
        self.launcher.index = launcher::with_added(&self.catalog, added, self.launcher.expanded);
    }
    pub(super) fn fold_added(&mut self) {
        self.launcher.expanded = !self.launcher.expanded;
        self.rebuild_index();
        self.hot = None;
        self.selected = self
            .launcher
            .index
            .iter()
            .position(|row| *row == Row::Fold)
            .unwrap_or(0);
        self.offset = self.selected.saturating_sub(self.rows() - 1);
        self.draw_popup();
    }
    pub(crate) fn search_box(&self) -> Option<Rect> {
        if self.config.edge.vertical() {
            return None;
        }
        self.cells
            .iter()
            .find_map(|(item, b)| (*item == Item::Search && b.w >= 130.).then_some(*b))
    }
    pub(super) fn show_editor(&self, fresh: bool) {
        if self.demo || self.launcher.renaming.is_some() {
            return;
        }
        // When the search box is collapsed, the field moves to the bottom
        // of the flyout. The idle Start menu has no visible search line.
        let hidden = self.fly == Fly::Start;
        if let Some(b) = self.search_box() {
            self.bar.edit(
                b.at(36., if hidden { b.h + 4. } else { 11. }, b.w - 52., 23.),
                fresh,
            );
        } else {
            let p = self.pop.frame;
            self.pop.edit(
                r(
                    40.,
                    if hidden { p.h + 4. } else { p.h - 30. },
                    p.w - 56.,
                    23.,
                ),
                fresh,
            );
        }
    }
    pub(super) fn end_editor(&self) {
        if self.demo {
            return;
        }
        if self.launcher.renaming.is_some() {
            self.pop.finish_editing();
        } else if self.search_box().is_some() {
            self.bar.finish_editing()
        } else {
            self.pop.finish_editing()
        }
    }
    pub(super) fn type_search(&mut self, text: String) {
        if self.fly == Fly::Start && !text.is_empty() {
            self.launcher.power = None;
            self.fly = Fly::Search;
            self.anchor = Some(Item::Search);
            self.launcher.from_start = true;
            self.position(818., 668.);
            self.show_editor(false);
        }
        if self.fly == Fly::Search {
            self.query = text;
            self.find();
            self.draw_popup();
            self.draw_bar();
        }
    }
    pub(super) fn search(&mut self) {
        self.switch(Fly::Search, Item::Search)
    }
    fn find(&mut self) {
        self.offset = 0;
        self.selected = 0;
        self.hot = None;
        self.launcher.keyboard = false;
        self.launcher.top = 0;
        let raw = model::search_text(&self.query);
        let section = self.launcher.category;
        let mut results = Vec::new();
        if section == Category::All && raw.is_empty() {
            // Local-only. No indexing of documents or storage of search history.
            for path in self
                .config
                .pins
                .iter()
                .chain(&self.config.tiles)
                .chain(&self.launcher.recent)
            {
                if let Some(a) = self
                    .catalog
                    .iter()
                    .chain(&self.launcher.custom)
                    .find(|a| a.path == *path)
                    && !results
                        .iter()
                        .any(|e: &Entry| matches!(&e.action,Hit::Launch(p) if p==path))
                {
                    results.push(Entry::app(a));
                }
                if results.len() == 5 {
                    break;
                }
            }
            self.launcher.top = results.len();
            for path in &self.launcher.recent {
                if let Some(a) = self
                    .running
                    .iter()
                    .chain(&self.catalog)
                    .find(|a| a.path == *path)
                {
                    results.push(Entry::app(a));
                }
            }
        } else {
            if matches!(section, Category::All | Category::Apps) {
                results.extend(model::search(&self.catalog, &raw).iter().map(Entry::app));
                results.extend(
                    model::search(&self.launcher.custom, &raw)
                        .iter()
                        .map(Entry::app),
                );
            }
            let normalized = |s: &str| model::search_text(s).replace(' ', "");
            let shortcut_query = normalized(&raw);
            for (kind, name, aliases, symbol, action) in shortcuts() {
                if action == Hit::Panel(Fly::Battery) && self.battery.is_none() {
                    continue;
                }
                if (section == Category::All || section == kind)
                    && (normalized(name).contains(&shortcut_query)
                        || model::search_text(aliases).contains(&raw))
                {
                    results.push(Entry {
                        name: name.into(),
                        section: kind,
                        glyph: symbol,
                        action,
                    });
                }
            }
            if !raw.is_empty() {
                results.sort_by_key(|e| normalized(&e.name) != shortcut_query);
            }
        }
        self.launcher.found = results;
    }
    fn home_search(&self) -> bool {
        self.query.trim().is_empty() && self.launcher.category == Category::All
    }
    pub(super) fn search_rows(&self) -> usize {
        if self.home_search() {
            return self.visible_home_items().max(1);
        }
        let extra = if self.search_box().is_some() { 0. } else { 40. };
        (((self.pop.frame.h - 108. - extra) / 52.).floor() as usize).max(1)
    }
    fn visible_home_items(&self) -> usize {
        let bottom = self.pop.frame.h - if self.search_box().is_some() { 0. } else { 40. };
        let recent = ((bottom - 370.) / 56.).floor() as usize;
        self.launcher.found.len().min(self.launcher.top + recent)
    }
    pub(super) fn launch_length(&self) -> usize {
        if self.fly == Fly::Start {
            self.launcher.index.len()
        } else if self.home_search() {
            self.visible_home_items()
        } else {
            self.launcher.found.len()
        }
    }
    pub(super) fn start_key(&mut self, code: u16) {
        if self.launcher.alphabet {
            self.launcher.letter_focus =
                launcher::step_letter(&self.launcher.index, self.launcher.letter_focus, code);
            self.hot = None;
            self.draw_popup();
            return;
        }
        let tile_count = if self.pop.frame.w >= GRID + 100. {
            self.config.tiles.len()
        } else {
            0
        };
        let old = self.launcher.focus;
        let groups = launcher::groups(self.pop.frame.w);
        let next = old.next(code, tile_count, groups);
        self.launcher.focus = next;
        self.launcher.alphabet = false;
        self.launcher.rail = matches!(next, Focus::Rail(_));
        self.launcher.rail_since = None;
        self.hot = None;
        match next {
            Focus::Idle => return,
            Focus::List => {
                if !self.launcher.keyboard || matches!(code, 125 | 126) {
                    self.step_launcher(code == 126);
                    return;
                }
            }
            Focus::Tile(i) => {
                let rows = launcher::tile_rows(self.pop.frame.h);
                let offset = &mut self.launcher.tile_offset;
                let (_, y) = launcher::tile_cell(i, groups);
                *offset = (*offset).min(y).max((y + 1).saturating_sub(rows));
            }
            Focus::Rail(_) => {}
        }
        self.draw_popup();
    }
    pub(super) fn cycle_filter(&mut self, backwards: bool) {
        let filters = [
            Category::All,
            Category::Apps,
            Category::Places,
            Category::Settings,
        ];
        let idx = filters
            .iter()
            .position(|c| *c == self.launcher.category)
            .unwrap_or(0);
        self.choose_category(filters[(idx + if backwards { 3 } else { 1 }) % 4]);
    }
    pub(super) fn step_launcher(&mut self, reverse: bool) {
        let n = self.launch_length();
        if n == 0 {
            return;
        }
        let mut next = if !self.launcher.keyboard && self.fly == Fly::Start {
            if reverse { n - 1 } else { self.offset }
        } else {
            (self.selected + if reverse { n - 1 } else { 1 }) % n
        };
        if self.fly == Fly::Start {
            self.launcher.focus = Focus::List;
            self.launcher.alphabet = false;
            self.launcher.rail = false;
            while matches!(self.launcher.index[next], Row::Header(_) | Row::Added) {
                next = (next + if reverse { n - 1 } else { 1 }) % n;
            }
        }
        self.launcher.keyboard = true;
        self.selected = next;
        if next < self.offset {
            self.offset = next.saturating_sub(1);
        }
        if next >= self.offset + self.rows() {
            self.offset = next + 1 - self.rows();
        }
        self.draw_popup();
    }
    pub(super) fn choose_result(&mut self) {
        if self.fly == Fly::Search {
            if let Some(e) = self.launcher.found.get(self.selected) {
                self.action(e.action.clone(), false);
            }
        } else if self.launcher.alphabet {
            if let Some(c) = self.launcher.letter_focus {
                self.letter(c);
            }
        } else if let Focus::Tile(i) = self.launcher.focus {
            if let Some(path) = self.config.tiles.get(i) {
                self.action(Hit::Tile(i, path.clone()), false);
            }
        } else if let Focus::Rail(i) = self.launcher.focus {
            if let Some((hit, _)) = self.hits.iter().filter(|(_, b)| b.x == 0.).nth(i) {
                self.action(hit.clone(), false);
            }
        } else if self.launcher.index.get(self.selected) == Some(&Row::Fold) {
            self.fold_added();
        } else if let Some(Row::App(i)) = self.launcher.index.get(self.selected) {
            self.action(
                Hit::Index(self.selected, self.catalog[*i].path.clone()),
                false,
            );
        }
    }
    pub(super) fn choose_category(&mut self, c: Category) {
        self.launcher.category = c;
        self.find();
        self.draw_popup();
        self.show_editor(false);
    }
    pub(super) fn letter(&mut self, letter: char) {
        if self.launcher.alphabet
            && let Some(i) = self
                .launcher
                .index
                .iter()
                .position(|r| *r == Row::Header(letter))
        {
            self.offset = i.min(self.launch_length().saturating_sub(self.rows()));
            self.selected = i + 1;
        }
        self.launcher.keyboard = false;
        self.launcher.focus = Focus::Idle;
        self.launcher.alphabet = !self.launcher.alphabet;
        self.launcher.letter_focus = self.launcher.alphabet.then_some(letter);
        self.draw_popup()
    }
    pub(super) fn hover_rail(&mut self, x: f64, y: f64) {
        if self.fly != Fly::Start
            || self.launcher.power.is_some()
            || self.launcher.renaming.is_some()
            || self.popup_down.is_some()
            || self.launcher.focus != Focus::Idle
            || self.launcher.sizing.is_some()
        {
            return;
        }
        if self.pop.frame.contains(x, y)
            && x - self.pop.frame.x < if self.launcher.rail { 256. } else { RAIL }
        {
            let since = self.launcher.rail_since.get_or_insert_with(Instant::now);
            if !self.launcher.rail && since.elapsed() >= Duration::from_millis(460) {
                self.launcher.rail = true;
                self.draw_popup();
            }
        } else {
            self.launcher.rail_since = None;
            if self.launcher.rail {
                self.launcher.rail = false;
                self.draw_popup();
            }
        }
    }
    pub(super) fn tile_drop(&self, x: f64, y: f64, hit: Option<&Hit>) -> Option<usize> {
        let p = self.pop.frame;
        if x < GRID
            || x >= p.w
            || y < 48.
            || y >= p.h
            || launcher::groups(p.w) == 0
            || self
                .start_grips()
                .into_iter()
                .flatten()
                .any(|b| b.contains(x, y))
        {
            return None;
        }
        match hit {
            Some(Hit::Tile(i, _)) => Some(*i),
            None => Some(self.config.tiles.len()),
            _ => None,
        }
    }
    pub(crate) fn start_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        let light = self.config.light;
        let panel = if light { 0xe8eef2 } else { 0x233039 };
        let hover = if light { 0xd3dce2 } else { 0x425059 };
        let tile = if light { 0xf9fbfc } else { 0x3a464e };
        let list_focus = self.launcher.focus == Focus::List;
        s.background(r(0., 0., w, h), panel, 0.74);
        if self.launcher.alphabet {
            let height = ((h - 30.) / 10.).min(55.).floor();
            for (i, c) in HEADINGS.chars().enumerate() {
                let b = r(
                    RAIL + 8. + (i % 4) as f64 * 62.,
                    12. + (i / 4) as f64 * height,
                    60.,
                    height - 2.,
                );
                let available = self.launcher.index.contains(&Row::Header(c));
                if available && self.hit(Hit::Letter(c), b) {
                    s.fill(b, hover);
                }
                if available && self.launcher.letter_focus == Some(c) {
                    s.border(b.inset(1.), t.fg, 1.);
                }
                s.center(
                    b,
                    c.to_string(),
                    if available {
                        t.accent
                    } else if light {
                        0x85898d
                    } else {
                        0x82919b
                    },
                    21.,
                );
            }
        } else {
            for j in 0..self.rows() {
                let i = self.offset + j;
                let Some(row) = self.launcher.index.get(i).copied() else {
                    break;
                };
                let b = r(54., 6. + j as f64 * ROW, 251., ROW);
                match row {
                    Row::Added => {
                        s.text(
                            b.at(10., 0., b.w - 12., ROW),
                            "最近追加されたもの",
                            t.fg,
                            13.,
                        );
                    }
                    Row::Fold => {
                        if self.hit(Hit::Fold, b) || list_focus && self.selected == i {
                            s.fill(b, hover)
                        }
                        let (label, x, g) = if self.launcher.expanded {
                            ("折りたたむ", 84., "tray")
                        } else {
                            ("展開", 41., "down")
                        };
                        s.text(b.at(10., 0., b.w - 12., ROW), label, t.fg, 13.);
                        s.glyph(g, b.at(x, 12., 12., 12.), t.fg);
                    }
                    Row::Header(c) => {
                        if self.hit(Hit::Letter(c), b) {
                            s.fill(b, hover)
                        }
                        s.center(b.at(6., 0., 32., ROW), c.to_string(), t.fg, 13.);
                    }
                    Row::App(k) => {
                        let app = self.catalog[k].clone();
                        let on = self.hit(Hit::Index(i, app.path.clone()), b);
                        if on || list_focus && self.selected == i {
                            s.fill(b, hover);
                        }
                        if list_focus && self.selected == i {
                            s.border(b, t.fg, 1.)
                        }
                        s.image(b.at(7., 3., 30., 30.), self.icon(&app.path));
                        let edit = self.launcher.edit_tiles;
                        s.text(
                            b.at(42., 0., b.w - if edit { 75. } else { 48. }, ROW),
                            app.name,
                            t.fg,
                            13.,
                        );
                        if edit {
                            let pinned = self.config.tiles.contains(&app.path);
                            s.glyph(
                                if pinned { "check" } else { "add" },
                                b.at(b.w - 24., 11., 14., 14.),
                                if pinned { t.accent } else { t.hint },
                            );
                        }
                    }
                }
            }
            let total = self.launcher.index.len();
            if total > self.rows() {
                let span = h - 22.;
                let len = (span * self.rows() as f64 / total as f64).max(28.);
                let y = 11. + (span - len) * self.offset as f64 / (total - self.rows()) as f64;
                s.fill(
                    r(315., y.floor(), 2., len.floor()),
                    if light { 0x788188 } else { 0xb2babf },
                );
            }
        }
        let groups = launcher::groups(w);
        if groups > 0 {
            let rows = launcher::tile_rows(h);
            let append = self.launcher.drag_target == Some(self.config.tiles.len());
            let (next_col, next_line) = launcher::tile_cell(self.config.tiles.len(), groups);
            let clipped = launcher::tile_height(self.config.tiles.len(), groups) > rows;
            let mut y = 8.;
            for row in 0..rows {
                let line = self.launcher.tile_offset + row;
                let heading = row == 0
                    || line.is_multiple_of(2) && y + 36. + 104. * (rows - row) as f64 - 4. <= h;
                if heading {
                    for section in 0..groups {
                        let index = launcher::tile_index(section * 3, line, groups).unwrap();
                        if index >= self.config.tiles.len() && !(row == 0 && section + 1 == groups)
                        {
                            continue;
                        }
                        let b = r(GRID * (1 + section) as f64, y, 308., 36.);
                        self.tile_header(
                            s,
                            t,
                            index / 6,
                            b,
                            row == 0 && section + 1 == groups,
                            clipped,
                        );
                    }
                    if clipped && row == 0 && self.launcher.renaming.is_none() {
                        for (d, x, g) in [(-1, w - 78., "tray"), (1, w - 46., "down")] {
                            let b = r(x, y, 30., 34.);
                            if self.hit(Hit::Tiles(d), b) {
                                s.fill(b, hover)
                            }
                            s.glyph(g, b.center(13., 13.), t.fg);
                        }
                    }
                    y += if row == 0 { 40. } else { 36. };
                }
                if append && line == next_line {
                    let x = GRID * (1 + next_col / 3) as f64 + (next_col % 3) as f64 * 104.;
                    s.border(r(x, y, 100., 100.), t.accent, 3.);
                }
                if (0..groups).all(|section| {
                    launcher::tile_index(section * 3, line, groups).unwrap()
                        >= self.config.tiles.len()
                }) {
                    break;
                }
                for col in 0..3 * groups {
                    let i = launcher::tile_index(col, line, groups).unwrap();
                    let Some(path) = self.config.tiles.get(i).cloned() else {
                        break;
                    };
                    let b = r(
                        GRID * (1 + col / 3) as f64 + (col % 3) as f64 * 104.,
                        y,
                        100.,
                        100.,
                    );
                    let app = self
                        .catalog
                        .iter()
                        .chain(&self.apps)
                        .find(|a| a.path == path);
                    let title = app.map(|a| a.name.clone()).unwrap_or_else(|| {
                        std::path::Path::new(&path)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into()
                    });
                    let on = self.hit(Hit::Tile(i, path.clone()), b);
                    s.fill(b, if on { hover } else { tile });
                    if self.launcher.drag_target == Some(i) {
                        s.border(b, t.accent, 3.);
                    } else if self.launcher.focus == Focus::Tile(i) {
                        s.border(b, t.fg, 2.);
                    } else if on {
                        s.border(b, if light { 0x8a9aa6 } else { 0x899197 }, 2.);
                    }
                    let icon = b.at(30., 29., 40., 40.);
                    s.image(icon, self.icon(&path));
                    s.text(b.at(7., 76., 88., 23.), title, t.fg, 12.);
                    if self.launcher.edit_tiles {
                        self.edit_tile_scene(s, t, b, i);
                    }
                }
                y += 104.;
            }
            if !append {
                self.tile_hint(s, t, y, h);
            } else if !(self.launcher.tile_offset..self.launcher.tile_offset + rows)
                .contains(&next_line)
            {
                s.fill(r(GRID, h - 34., w - GRID, 34.), panel);
                s.text(
                    r(GRID + 8., h - 34., w - GRID - 8., 34.),
                    "末尾に追加",
                    t.fg,
                    13.,
                );
            }
        }
        let rail_width = if self.launcher.rail { 256. } else { RAIL };
        if self.launcher.rail {
            s.fill(
                r(0., 0., rail_width, h),
                if light { 0xf4f7f9 } else { 0x293843 },
            );
            s.fill(
                r(rail_width, 0., 1., h),
                if light { 0xcbd4da } else { 0x1f2c35 },
            );
            self.hits.retain(|(_, b)| b.x >= rail_width);
        }
        let rows = [
            (4., "menu", "スタート", Hit::Rail),
            (
                h - 240.,
                "account",
                "アカウント",
                Hit::Url(menu::ACCOUNT_URL),
            ),
            (
                h - 192.,
                "document",
                "ドキュメント",
                Hit::Place("Documents"),
            ),
            (h - 144., "picture", "ピクチャ", Hit::Place("Pictures")),
            (
                h - 96.,
                "settings",
                "設定",
                Hit::Preferences(crate::preferences::Page::Home),
            ),
            (h - 48., "power", "電源", Hit::Power),
        ];
        for (i, (y, glyph, label, action)) in rows.into_iter().enumerate() {
            if y < 0. {
                continue;
            }
            let b = r(0., y, rail_width, RAIL);
            if self.hit(action, b) {
                s.fill(b, hover)
            }
            if self.launcher.focus == Focus::Rail(i) {
                s.border(b.inset(1.), t.fg, 1.);
            }
            let size = if glyph == "account" { 20. } else { 16. };
            s.glyph(glyph, b.at(0., 0., RAIL, RAIL).center(size, size), t.fg);
            if self.launcher.rail {
                s.text(b.at(54., 0., 190., RAIL), label, t.fg, 14.);
            }
        }
        if let Some(selected) = self.launcher.power {
            self.hits.retain(|(hit, _)| *hit == Hit::Power);
            let bg = r(0., h - 48. - 134., 256., 134.);
            s.fill(bg, if light { 0xfafafa } else { 0x252525 });
            s.border(bg, if light { 0xbababa } else { 0x101010 }, 1.);
            for (i, (icon, label)) in [
                ("moon", "スリープ…"),
                ("power", "システム終了…"),
                ("restart", "再起動…"),
            ]
            .into_iter()
            .enumerate()
            {
                let b = bg.at(2., 7. + 40. * i as f64, 252., 40.);
                if self.hit(Hit::PowerChoice(i), b) || self.launcher.keyboard && selected == i {
                    s.fill(b, hover);
                }
                s.glyph(icon, b.at(14., 11., 18., 18.), t.fg);
                s.text(b.at(46., 0., 200., 40.), label, t.fg, 14.);
            }
        }
    }
    pub(crate) fn search_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        let light = self.config.light;
        let body = if light { 0xf3f5f6 } else { 0x2e3e47 };
        let header = if light { 0xe7edf0 } else { 0x22323c };
        let tile = if light { WHITE } else { 0x415059 };
        let hover = if light { 0xdbe5ec } else { 0x54646e };
        let selected = if light { 0xcce8ff } else { 0x365c79 };
        let home = self.home_search();
        let compact = self.search_box().is_none();
        let bottom = if compact { h - 40. } else { h };
        s.background(r(0., 0., w, h), body, 0.80);
        s.fill(r(0., 0., w, 54.), header);
        let mut x = if w < 420. { 2. } else { 14. };
        for c in [
            Category::All,
            Category::Apps,
            Category::Places,
            Category::Settings,
        ] {
            let active = c == self.launcher.category;
            let width = if w < 420. {
                if c == Category::Places {
                    81.
                } else {
                    ((w - 141.) / 3.).floor().min(68.)
                }
            } else if c == Category::Places {
                98.
            } else {
                68.
            };
            let b = r(x, 0., width, 54.);
            if self.hit(Hit::Category(c), b) {
                s.fill(b, hover)
            }
            s.center(b, c.label(), t.fg, 14.);
            if active {
                s.fill(b.at(0., 50., b.w, 4.), t.accent)
            }
            x += b.w;
        }
        if w >= 420. {
            let account = r(w - 98., 4., 40., 44.);
            if self.hit(Hit::Url(menu::ACCOUNT_URL), account) {
                s.fill(account, hover)
            }
            s.glyph("account", account.center(19., 19.), t.fg);
        }
        let more = r(w - 52., 4., 44., 44.);
        if self.hit(Hit::Settings, more) {
            s.fill(more, hover)
        }
        s.center(more, "···", t.fg, 23.);
        if home {
            s.heading(r(26., 70., w - 52., 40.), "上位のアプリ", t.fg, 13.);
            let tw = ((w - 52. - 32.) / 5.).floor();
            for i in 0..self.launcher.top {
                let entry = self.launcher.found[i].clone();
                let b = r(26. + (tw + 8.) * i as f64, 116., tw, 96.);
                let over = self.hit(
                    match &entry.action {
                        Hit::Launch(p) => Hit::Index(i, p.clone()),
                        hit => hit.clone(),
                    },
                    b,
                );
                s.fill(b, if over { hover } else { tile });
                if self.launcher.keyboard && self.selected == i {
                    s.border(b, t.accent, 2.);
                }
                entry.icon(self, s, b.at(0., 10., tw, 44.).center(40., 40.), t);
                s.center(b.at(6., 53., tw - 12., 30.), entry.name, t.fg, 14.);
            }
            s.heading(
                r(26., 237., w - 52., 40.),
                "最近のアクティビティ",
                t.fg,
                13.,
            );
            if self.launcher.found.len() == self.launcher.top {
                s.text(
                    r(26., 292., w - 52., 36.),
                    "ここに最近使ったアプリが表示されます",
                    t.hint,
                    13.,
                );
            }
            for i in self.launcher.top..self.launcher.found.len() {
                let entry = self.launcher.found[i].clone();
                let b = r(
                    26.,
                    284. + (i - self.launcher.top) as f64 * 56.,
                    w - 52.,
                    56.,
                );
                if b.y + b.h > bottom - 86. {
                    break;
                }
                let over = self.hit(
                    match &entry.action {
                        Hit::Launch(p) => Hit::Index(i, p.clone()),
                        hit => hit.clone(),
                    },
                    b,
                );
                if over {
                    s.fill(b, hover);
                }
                if self.launcher.keyboard && self.selected == i {
                    s.border(b, t.accent, 2.);
                }
                s.fill(b.at(0., 0., b.w, 1.), t.line);
                entry.icon(self, s, b.at(14., 9., 38., 38.), t);
                s.text(b.at(64., 0., b.w * 0.54 - 64., b.h), entry.name, t.fg, 14.);
                s.text(b.at(b.w * 0.58, 0., b.w * 0.4, b.h), "アプリ", t.hint, 13.);
            }
            if bottom >= 450. {
                s.heading(
                    r(26., bottom - 81., w - 52., 30.),
                    "クイック検索",
                    t.fg,
                    13.,
                );
                for (i, (name, symbol, action)) in [
                    ("ダウンロード", "folder", Hit::Place("Downloads")),
                    ("システム設定", "settings", Hit::Url(menu::SYSTEM_URL)),
                    ("タスク バー", "start", Hit::Settings),
                ]
                .into_iter()
                .enumerate()
                {
                    let step = ((w - 44.) / 3.).floor().min(146.);
                    let b = r(26. + i as f64 * step, bottom - 48., step - 8., 36.);
                    let over = self.hit(action, b);
                    s.fill(b, if over { hover } else { tile });
                    s.glyph(symbol, b.at(10., 10., 16., 16.), t.fg);
                    s.text(b.at(34., 0., b.w - 40., b.h), name, t.fg, 13.);
                }
            }
        } else if self.launcher.found.is_empty() {
            s.glyph("search", r(w / 2. - 18., bottom * 0.40, 36., 36.), t.hint);
            s.center(
                r(30., bottom * 0.40 + 50., w - 60., 42.),
                "検索結果が見つかりません",
                t.fg,
                17.,
            );
        } else {
            let split = (w * 0.46).floor();
            s.heading(
                r(20., 60., split - 32., 39.),
                if self.offset == 0 && !self.query.is_empty() {
                    "最も一致する検索結果"
                } else {
                    "検索結果"
                },
                t.fg,
                13.,
            );
            for j in 0..self.search_rows() {
                let i = j + self.offset;
                let Some(entry) = self.launcher.found.get(i).cloned() else {
                    break;
                };
                let b = r(0., 100. + 52. * j as f64, split, 52.);
                let over = self.hit(entry.action.clone(), b);
                if self.selected == i {
                    s.fill(b, selected);
                    s.fill(b.at(0., 0., 3., b.h), t.accent);
                } else if over {
                    s.fill(b, hover)
                }
                entry.icon(self, s, b.at(16., 7., 38., 38.), t);
                s.text(
                    b.at(66., 6., b.w - 106., 22.),
                    entry.name,
                    best_text(t, light, self.selected == i),
                    14.,
                );
                s.text(
                    b.at(66., 26., b.w - 106., 20.),
                    entry.section.label(),
                    t.hint,
                    12.,
                );
                let details = b.at(b.w - 40., 0., 40., b.h);
                let focus = self.hit(Hit::Inspect(i), details);
                if focus {
                    s.fill(details, hover);
                }
                if self.selected == i || over || focus {
                    s.glyph("right", details.center(14., 14.), t.fg);
                }
            }
            let b = r(split + 10., 68., w - split - 25., bottom - 84.);
            s.fill(b, tile);
            if let Some(entry) = self.launcher.found.get(self.selected).cloned() {
                entry.icon(self, s, b.at(0., 24., b.w, 78.).center(72., 72.), t);
                s.center(b.at(18., 112., b.w - 36., 30.), entry.name, t.fg, 19.);
                s.center(
                    b.at(18., 143., b.w - 36., 23.),
                    entry.section.label(),
                    t.hint,
                    13.,
                );
                s.fill(b.at(18., 188., b.w - 36., 1.), t.line);
                let mut actions = vec![("開く", "open", entry.action.clone())];
                if let Hit::Launch(path) = entry.action {
                    for (tile, pinned) in [
                        (true, self.config.tiles.contains(&path)),
                        (false, self.config.pins.contains(&path)),
                    ] {
                        let title = match (tile, pinned) {
                            (true, true) => "スタートからピン留めを外す",
                            (true, false) => "スタートにピン留めする",
                            (false, true) => "タスク バーからピン留めを外す",
                            (false, false) => "タスク バーにピン留めする",
                        };
                        actions.push((title, "pin", Hit::Pin(path.clone(), tile)));
                    }
                }
                for (i, (name, glyph, hit)) in actions.into_iter().enumerate() {
                    let row = b.at(8., 204. + i as f64 * 42., b.w - 16., 42.);
                    if row.y + row.h > b.y + b.h {
                        break;
                    }
                    if self.hit(hit, row) {
                        s.fill(row, hover)
                    }
                    s.glyph(glyph, row.at(16., 13., 16., 16.), t.fg);
                    s.text(row.at(46., 0., row.w - 52., row.h), name, t.fg, 14.);
                }
            }
        }
        if compact {
            let b = r(0., bottom, w, 40.);
            s.fill(b, WHITE);
            s.border(b, BLUE, 2.);
            s.glyph("search", b.at(12., 11., 18., 18.), 0x151515);
            if self.demo || self.query.is_empty() {
                s.text(
                    b.at(43., 0., b.w - 54., 40.),
                    if self.query.is_empty() {
                        "ここに入力して検索"
                    } else {
                        &self.query
                    },
                    0x333333,
                    14.,
                );
            }
        }
    }
}
fn best_text(t: &Theme, light: bool, selected: bool) -> u32 {
    if light && selected { 0x003657 } else { t.fg }
}
fn shortcuts() -> [(Category, &'static str, &'static str, &'static str, Hit); 26] {
    use crate::preferences::Page;
    use Category::{Places, Settings};
    [
        (
            Places,
            "ドキュメント",
            "書類 documents",
            "document",
            Hit::Place("Documents"),
        ),
        (
            Places,
            "ダウンロード",
            "downloads",
            "folder",
            Hit::Place("Downloads"),
        ),
        (
            Places,
            "デスクトップ",
            "desktop",
            "view",
            Hit::Place("Desktop"),
        ),
        (
            Places,
            "ピクチャ",
            "写真 pictures",
            "picture",
            Hit::Place("Pictures"),
        ),
        (
            Places,
            "ミュージック",
            "音楽 music",
            "folder",
            Hit::Place("Music"),
        ),
        (
            Places,
            "ビデオ",
            "ムービー movies videos",
            "folder",
            Hit::Place("Movies"),
        ),
        (
            Settings,
            "設定",
            "tenbar settings ホーム 個人用設定",
            "settings",
            Hit::Preferences(Page::Home),
        ),
        (
            Settings,
            "はじめの設定",
            "初期設定 権限 許可 Dock setup",
            "settings",
            Hit::Preferences(Page::Setup),
        ),
        (
            Settings,
            "タスク バーの設定",
            "taskbar task bar タスクバー 位置 自動非表示",
            "taskbar",
            Hit::Settings,
        ),
        (
            Settings,
            "TenBar の更新",
            "自動更新 アップデート バージョン 今すぐ確認 update",
            "restart",
            Hit::Preferences(Page::Update),
        ),
        (
            Settings,
            "通知領域",
            "システムトレー システムトレイ システム トレイ システム トレー tray 時計",
            "tray",
            Hit::Preferences(Page::Area),
        ),
        (
            Settings,
            "表示するアイコン",
            "アイコン 隠れているインジケーター 並び替え",
            "tray",
            Hit::Preferences(Page::Icons),
        ),
        (
            Settings,
            "システム アイコン",
            "時計 音量 通知領域 電源",
            "actions",
            Hit::Preferences(Page::System),
        ),
        (
            Settings,
            "Mac のメニューバーから追加",
            "メニュー 上部 menu bar menubar",
            "add",
            Hit::Preferences(Page::Extras),
        ),
        (
            Settings,
            "Windows キー",
            "windowsキー win 単押し ショートカット command コマンド キー割り当て",
            "keyboard",
            Hit::Preferences(Page::Keys),
        ),
        (
            Settings,
            "タイルを編集",
            "スタート ピン留め タイル名 仕事効率化 探る",
            "tiles",
            Hit::EditTiles,
        ),
        (
            Settings,
            "コントロール センター",
            "コントロールセンター 明るさ control center",
            "settings",
            Hit::Panel(Fly::Control),
        ),
        (
            Settings,
            "システム設定",
            "settings 環境設定",
            "settings",
            Hit::Url(menu::SYSTEM_URL),
        ),
        (
            Settings,
            "ネットワーク",
            "wifi wi-fi wi‑fi インターネット 有線 LAN イーサネット",
            "network",
            Hit::Panel(Fly::Network),
        ),
        (
            Settings,
            "音量ミキサー",
            "音量 サウンド audio volume mixer",
            "sound",
            Hit::Panel(Fly::Sound),
        ),
        (
            Settings,
            "バッテリー",
            "電池 残量 残り時間 低電力モード battery",
            "battery",
            Hit::Panel(Fly::Battery),
        ),
        (
            Settings,
            "プレビュー",
            "サムネイル 画面収録 ウィンドウの切り替え preview",
            "view",
            Hit::Preferences(Page::Preview),
        ),
        (
            Settings,
            "電源",
            "再起動 システム終了 スリープ restart",
            "power",
            Hit::Power,
        ),
        (
            Settings,
            "通知",
            "アクション センター notifications",
            "actions",
            Hit::Url(menu::NOTIFY_URL),
        ),
        (
            Settings,
            "アカウント",
            "ユーザー accounts",
            "account",
            Hit::Url(menu::ACCOUNT_URL),
        ),
        (
            Settings,
            "Bluetooth",
            "ブルートゥース",
            "bluetooth",
            Hit::Url(menu::BT_URL),
        ),
    ]
}
