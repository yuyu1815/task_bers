use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default, Copy)]
pub enum Edge {
    #[default]
    Bottom,
    Left,
    Top,
    Right,
}
impl Edge {
    pub fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default, Copy)]
pub enum Search {
    #[default]
    Box,
    Icon,
    Off,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default, Copy)]
pub enum WinKey {
    #[default]
    Both,
    Left,
    Right,
    Off,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Numbers,
    New,
    Last,
    Jump,
    Desktop,
    Apps,
    Tray,
    Find,
    Settings,
    Actions,
    Quick,
    View,
    Calendar,
}
impl Shortcut {
    pub const ALL: [Self; 13] = [
        Self::Numbers,
        Self::New,
        Self::Last,
        Self::Jump,
        Self::Desktop,
        Self::Apps,
        Self::Tray,
        Self::Find,
        Self::Settings,
        Self::Actions,
        Self::Quick,
        Self::View,
        Self::Calendar,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Numbers => "⌘ ＋ 数字　固定アプリ",
            Self::New => "⌘ ⇧ ＋ 数字　新規起動",
            Self::Last => "⌘ Ctrl ＋ 数字　直前の窓",
            Self::Jump => "⌘ ⌥ ＋ 数字　右クリック",
            Self::Desktop => "⌘ ＋ D　デスクトップ",
            Self::Apps => "⌘ ＋ T　アプリを順送り",
            Self::Tray => "⌘ ＋ B　通知領域に移動",
            Self::Find => "⌘ ＋ S　検索",
            Self::Settings => "⌘ ＋ I　設定",
            Self::Actions => "⌘ ＋ A　アクション センター",
            Self::Quick => "⌘ ＋ X　スタートのメニュー",
            Self::View => "⌘ ＋ Tab　タスク ビュー",
            Self::Calendar => "⌘ ⌥ ＋ D　日付と時刻",
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppVolume {
    pub value: u8,
    pub muted: bool,
}
impl AppVolume {
    pub fn new(value: u8) -> Self {
        Self {
            value: value.min(100),
            muted: false,
        }
    }

    pub fn toggled(self) -> Self {
        Self {
            muted: !self.muted,
            ..self
        }
    }

    pub fn adjusted(self) -> bool {
        self.muted || self.value < 100
    }

    pub fn gain(self) -> f32 {
        if self.muted {
            return 0.;
        }
        let fraction = f32::from(self.value.min(100)) / 100.;
        fraction * fraction
    }
}
impl Default for AppVolume {
    fn default() -> Self {
        Self::new(100)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Setup {
    pub seen: u16,
    pub open: bool,
    pub had_accessibility: bool,
    pub had_capture: bool,
    pub skipped_accessibility: bool,
    pub skipped_capture: bool,
    pub skipped_dock: bool,
    // Store CoreDock's numbers so an unknown future value never invalidates Config.
    pub dock_before: Option<u8>,
    pub dock_after: Option<u8>,
    // Undo for an earlier move while a second move is still unconfirmed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dock_previous: Option<u8>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub setup: Setup,
    pub auto_update: bool,
    pub app_volumes: BTreeMap<String, AppVolume>,
    pub mixer_verified: bool,
    pub pins: Vec<String>,
    pub tray: Vec<crate::tray::Entry>,
    pub tray_all: bool,
    pub tiles: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tile_titles: Vec<String>,
    pub edge: Edge,
    pub display: u32,
    pub search: Search,
    pub small: bool,
    pub bar_rows: u8,
    pub vertical_width: u16,
    pub start_height: u16,
    pub start_groups: u8,
    pub auto_hide: bool,
    pub hide_fullscreen: bool,
    pub hide_maximized: bool,
    pub fit_windows: bool,
    pub fit_tiled: bool,
    pub show_view: bool,
    pub show_added: bool,
    pub light: bool,
    pub transparent: bool,
    pub quick_expanded: bool,
    pub labels: bool,
    pub previews: bool,
    pub window_peek: bool,
    pub peek: bool,
    pub delay_ms: u64,
    pub win_key: WinKey,
    #[serde(skip_serializing)]
    pub win_combos: bool,
    pub shortcuts: Vec<Shortcut>,
    pub seconds: bool,
    // Round-trip the legacy setting. Bar geometry no longer depends on it.
    pub locked: bool,
}
impl Default for Config {
    fn default() -> Self {
        let pins = [
            "/Applications/Safari.app",
            "/System/Applications/Mail.app",
            "/System/Applications/Notes.app",
            "/System/Applications/Calendar.app",
        ]
        .into_iter()
        .filter(|p| Path::new(p).exists())
        .map(String::from)
        .collect::<Vec<_>>();
        let mut tiles = pins.clone();
        tiles.extend(
            ["Calculator", "Music", "Photos", "App Store", "Maps"]
                .map(|s| format!("/System/Applications/{s}.app"))
                .into_iter()
                .filter(|p| Path::new(p).exists()),
        );
        Self {
            setup: Setup::default(),
            auto_update: true,
            app_volumes: BTreeMap::new(),
            mixer_verified: false,
            pins,
            tray: crate::tray::defaults(),
            tray_all: false,
            tiles,
            tile_titles: vec![],
            edge: Edge::Bottom,
            display: 0,
            search: Search::Box,
            small: false,
            bar_rows: 1,
            vertical_width: 0,
            start_height: crate::launcher::MENU_HEIGHT as u16,
            start_groups: 1,
            auto_hide: false,
            hide_fullscreen: true,
            hide_maximized: true,
            fit_windows: false,
            fit_tiled: true,
            show_view: true,
            show_added: true,
            light: false,
            transparent: true,
            quick_expanded: true,
            labels: false,
            previews: true,
            window_peek: true,
            peek: false,
            delay_ms: 380,
            win_key: WinKey::Both,
            win_combos: false,
            shortcuts: vec![],
            seconds: false,
            locked: true,
        }
    }
}
impl Config {
    pub fn tile_title(&self, group: usize) -> &str {
        self.tile_titles
            .get(group)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(match group {
                0 => "仕事効率化",
                1 => "探る",
                _ => "その他",
            })
    }
    pub fn rename_tiles(&mut self, group: usize, name: &str) {
        if group >= self.tiles.len().div_ceil(6) {
            return;
        }
        if self.tile_titles.len() <= group {
            self.tile_titles.resize(group + 1, String::new());
        }
        self.tile_titles[group] = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(32)
            .collect();
        while self.tile_titles.last().is_some_and(String::is_empty) {
            self.tile_titles.pop();
        }
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut c: Self = serde_json::from_slice(&fs::read(path)?)?;
        c.app_volumes.retain(|key, level| {
            level.value = level.value.min(100);
            !key.is_empty() && level.adjusted()
        });
        for list in [&mut c.pins, &mut c.tiles] {
            let mut seen = HashSet::new();
            list.retain(|x| {
                x.ends_with(".app") && Path::new(x).is_absolute() && seen.insert(x.clone())
            });
        }
        crate::tray::normalize(&mut c.tray);
        if c.win_combos {
            // Keep exactly the shortcuts the user enabled in 0.1.
            use Shortcut::*;
            c.shortcuts = vec![Numbers, New, Desktop, Apps, Tray, Find, Settings, Actions];
            c.win_combos = false;
        }
        c.start_height = c.start_height.max(304);
        c.start_groups = c.start_groups.max(1);
        c.bar_rows = c.bar_rows.clamp(1, 12);
        c.delay_ms = c.delay_ms.clamp(100, 2000);
        Ok(c)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::storage::replace(path, &serde_json::to_vec_pretty(self)?)
    }
    pub fn reorder(&mut self, path: String, index: usize) {
        self.pins.retain(|p| *p != path);
        self.pins.insert(index.min(self.pins.len()), path);
    }
}

#[test]
fn mixer_settings_are_optional_and_keep_the_level_when_muted() {
    let dir = std::env::temp_dir().join(format!("tenbar-mixer-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("settings.json");
    fs::write(&file, br#"{"seconds":true,"auto_update":false}"#).unwrap();
    let mut c = Config::load(&file).unwrap();
    assert!(c.app_volumes.is_empty() && !c.mixer_verified);
    assert!(c.seconds && !c.auto_update);
    assert_eq!(AppVolume::new(255).gain(), 1.);
    assert_eq!(AppVolume::new(0).gain(), 0.);
    let half = AppVolume::new(50);
    assert_eq!(half.gain(), 0.25);
    c.app_volumes
        .insert("com.apple.Music".into(), half.toggled());
    c.app_volumes
        .insert("exe:/usr/bin/afplay".into(), AppVolume::new(17));
    c.mixer_verified = true;
    c.save(&file).unwrap();
    let saved = Config::load(&file).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
    assert_eq!(saved, c);
    let music = saved.app_volumes["com.apple.Music"];
    assert_eq!(music.gain(), 0.);
    assert_eq!(music.toggled(), half);
    assert!(AppVolume::default().toggled().adjusted());
    assert!(!AppVolume::default().adjusted());
}

#[test]
fn settings_before_updates_default_to_on_and_preserve_an_explicit_opt_out() {
    let mut c: Config = serde_json::from_str(r#"{"seconds":true,"auto_hide":true}"#).unwrap();
    assert!(c.auto_update && c.seconds && c.auto_hide);
    c.auto_update = false;
    let saved: Config = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    assert_eq!(saved, c);
}

#[test]
fn old_json_enables_tiling_independently_of_maximized_windows() {
    for legacy in [false, true] {
        let mut c: Config = serde_json::from_value(serde_json::json!({
            "locked": false, "fit_windows": legacy, "edge": "Right", "vertical_width": 133
        }))
        .unwrap();
        assert!(c.fit_tiled);
        assert_eq!(c.fit_windows, legacy);
        assert_eq!((c.edge, c.vertical_width), (Edge::Right, 133));
        c.fit_tiled = false;
        let saved: Config = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(saved, c);
    }
}

#[test]
fn tile_titles_round_trip_and_empty_input_restores_the_default() {
    let mut c: Config = serde_json::from_str("{}").unwrap();
    c.tiles = (0..9).map(|i| format!("/{i}.app")).collect();
    assert_eq!(c.tile_title(0), "仕事効率化");
    c.rename_tiles(1, "  よく使う\n道具  ");
    c.rename_tiles(usize::MAX, "無効なグループ");
    let mut saved: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(saved.tile_title(0), "仕事効率化");
    assert_eq!(saved.tile_title(1), "よく使う道具");
    saved.rename_tiles(1, " ");
    assert_eq!(saved.tile_title(1), "探る");
    assert!(saved.tile_titles.is_empty());
}

pub fn toggle(list: &mut Vec<String>, path: &str) {
    if let Some(idx) = list.iter().position(|p| p == path) {
        list.remove(idx);
    } else {
        list.push(path.to_string());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub path: String,
    pub name: String,
    pub pid: i32,
    pub hidden: bool,
}
impl App {
    pub fn new(path: String, name: String) -> Self {
        Self {
            path,
            name,
            pid: 0,
            hidden: false,
        }
    }
    pub fn from_path(path: &str) -> Self {
        let name = Path::new(path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Self::new(path.into(), name)
    }
    pub fn running(&self) -> bool {
        self.pid > 0
    }
}
pub fn grouped(pins: &[String], running: &[App], catalog: &[App]) -> Vec<App> {
    let mut result = vec![];
    for p in pins {
        if let Some(a) = running.iter().chain(catalog).find(|a| a.path == *p) {
            result.push(a.clone());
        } else {
            result.push(App::from_path(p));
        }
    }
    for app in running {
        if !result.iter().any(|a| a.path == app.path) {
            result.push(app.clone())
        }
    }
    result
}

/// Fold full-width Latin characters and katakana without changing titles
/// or the text held by the native input method.
pub fn search_text(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap(),
            '　' => ' ',
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn search(catalog: &[App], raw: &str) -> Vec<App> {
    let query = search_text(raw);
    if query.is_empty() {
        return catalog.to_vec();
    }
    let mut results = Vec::new();
    for a in catalog {
        let name = search_text(&a.name);
        let english = Path::new(&a.path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let aliases = match english.as_str() {
            "calculator" => "計算機 電卓 でんたく",
            "calendar" => "カレンダー かれんだー",
            "notes" => "メモ めも",
            "mail" => "メール めーる",
            "music" => "ミュージック 音楽",
            "photos" => "写真 フォト",
            "maps" => "地図 マップ",
            "safari" => "サファリ ブラウザ",
            "terminal" => "ターミナル 端末",
            "system settings" => "システム設定 環境設定",
            "textedit" => "テキストエディット メモ帳",
            "preview" => "プレビュー",
            "clock" => "時計 タイマー",
            _ => "",
        };
        let aliases = search_text(aliases);
        let score = [name.as_str(), english.as_str(), aliases.as_str()]
            .into_iter()
            .map(|n| {
                if n == query {
                    0
                } else if n.starts_with(&query) {
                    1
                } else if n.contains(&query) {
                    2
                } else {
                    3
                }
            })
            .min()
            .unwrap();
        if score < 3 {
            results.push((score, a.clone()));
        }
    }
    results.sort_by_key(|x| x.0);
    results.into_iter().map(|x| x.1).collect()
}

/// A standalone modifier produces exactly one toggle, on release. Keycodes
/// outside these two modifiers are never stored.
#[derive(Default)]
pub struct SingleWin {
    candidate: Option<u16>,
    held: bool,
}
impl SingleWin {
    pub fn pending(&self) -> bool {
        self.candidate.is_some()
    }
    pub fn cancel(&mut self) {
        self.candidate = None
    }
    pub fn flags(&mut self, side: WinKey, code: u16, command_down: bool, other: bool) -> bool {
        let valid = matches!(
            (side, code),
            (WinKey::Both, 54 | 55) | (WinKey::Left, 55) | (WinKey::Right, 54)
        );
        // CGEventFlags aggregates both Command keys. Only an up -> down
        // transition starts a gesture. A second modifier, a chord or a drag
        // invalidates it until both keys have been released.
        let was_down = std::mem::replace(&mut self.held, command_down);
        let old = self.candidate.take();
        if !valid || other {
            return false;
        }
        if command_down {
            if !was_down {
                self.candidate = Some(code);
            }
            false
        } else {
            old == Some(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_or_chord() {
        let mut w = SingleWin::default();
        let mut f = |code, down, other| w.flags(WinKey::Both, code, down, other);
        assert!(!f(55, true, false));
        assert!(f(55, false, false));
        assert!(!f(55, false, false));
        assert!(!f(54, true, false));
        assert!(f(54, false, false));
        assert!(!f(55, true, false));
        assert!(!f(56, true, true));
        assert!(!f(55, false, false));
        w.flags(WinKey::Both, 54, true, false);
        w.cancel();
        assert!(!w.flags(WinKey::Both, 54, false, false));
        assert!(!w.flags(WinKey::Left, 54, true, false));
        assert!(!w.flags(WinKey::Left, 54, false, false));
    }
    #[test]
    fn rolling_both_modifiers_cannot_trigger_start() {
        for side in [WinKey::Left, WinKey::Right, WinKey::Both] {
            for (a, b) in [(54, 55), (55, 54)] {
                let mut w = SingleWin::default();
                for (code, down) in [(a, true), (b, true), (a, true), (b, false)] {
                    assert!(!w.flags(side, code, down, false));
                }
                assert!(!w.flags(WinKey::Both, a, true, false));
                assert!(w.flags(WinKey::Both, a, false, false));
            }
        }
    }
    #[test]
    fn pin_order_and_save() {
        let mut c = Config {
            pins: vec!["/A.app".into(), "/B.app".into()],
            ..Config::default()
        };
        c.reorder("/A.app".into(), 1);
        c.reorder("/C.app".into(), 20);
        assert_eq!(c.pins, ["/B.app", "/A.app", "/C.app"]);
        let file = std::env::temp_dir().join(format!("tenbar-test-{}.json", std::process::id()));
        c.save(&file).unwrap();
        assert_eq!(Config::load(&file).unwrap(), c);
        fs::remove_file(file).unwrap();
    }
    #[test]
    fn search_and_group() {
        let mut list = vec![
            App::new("/A.app".into(), "My Mail".into()),
            App::new("/Mail.app".into(), "メール".into()),
        ];
        assert_eq!(search(&list, "mail")[0].name, "メール");
        assert_eq!(search(&list, " メー ").len(), 1);
        list[1].pid = 123;
        let g = grouped(&["/Mail.app".into()], &list, &[]);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].pid, 123);
    }
}

#[cfg(test)]
mod edge_cases {
    use super::*;
    #[test]
    fn modifier_side_lockout_and_input_cancellation() {
        let mut state = SingleWin::default();
        for side in [WinKey::Both, WinKey::Left, WinKey::Right, WinKey::Off] {
            for key in [54u16, 55] {
                assert!(!state.flags(side, key, true, false));
                let valid = side == WinKey::Both
                    || (side == WinKey::Left && key == 55)
                    || (side == WinKey::Right && key == 54);
                assert_eq!(state.flags(side, key, false, false), valid);
                state.flags(side, key, true, false);
                state.cancel();
                assert!(!state.flags(side, key, false, false));
            }
        }
    }
    #[test]
    fn search_japanese_and_english() {
        let list = [
            App::new(
                "/System/Applications/Calculator.app".into(),
                "計算機".into(),
            ),
            App::new(
                "/System/Applications/Calendar.app".into(),
                "カレンダー".into(),
            ),
        ];
        for q in ["計算機", "電卓", "CALC", "でんたく"] {
            assert_eq!(search(&list, q), [list[0].clone()])
        }
        assert_eq!(search(&list, "Cal").len(), 2);
        assert!(search(&list, "missing").is_empty());
    }
    #[test]
    fn independent_pins_and_multiple_instances() {
        let mut a = App::new("/Notes.app".into(), "メモ".into());
        a.pid = 20;
        let mut other = a.clone();
        other.pid = 25;
        let mut pins = vec![];
        let tiles = vec![a.path.clone()];
        toggle(&mut pins, &a.path);
        assert_eq!(grouped(&pins, &[a.clone(), other], &[]), [a.clone()]);
        toggle(&mut pins, &a.path);
        assert!(pins.is_empty());
        assert_eq!(tiles, [a.path]);
    }
    #[test]
    fn sanitize_persisted_settings() {
        let file = std::env::temp_dir().join(format!("tenbar-invalid-{}.json", std::process::id()));
        fs::write(
            &file,
            br#"{"pins":["/A.app","/A.app","a","name.app","/tmp/file.txt"],"delay_ms":99999}"#,
        )
        .unwrap();
        let c = Config::load(&file).unwrap();
        assert_eq!(c.pins, ["/A.app"]);
        assert_eq!(c.delay_ms, 2000);
        assert_eq!(c.edge, Edge::Bottom);
        fs::write(&file, b"{").unwrap();
        assert!(Config::load(&file).is_err());
        fs::remove_file(file).unwrap();
    }
}

#[test]
fn migrate_only_the_previous_shortcuts() {
    let file =
        std::env::temp_dir().join(format!("tenbar-prev-shortcuts-{}.json", std::process::id()));
    for enabled in [false, true] {
        std::fs::write(&file, format!(r#"{{"win_combos": {enabled}}}"#)).unwrap();
        let old = Config::load(&file).unwrap();
        assert_eq!(old.shortcuts.contains(&Shortcut::Apps), enabled);
        assert_eq!(old.shortcuts.contains(&Shortcut::Numbers), enabled);
        assert!(!old.shortcuts.contains(&Shortcut::Quick));
        assert!(!old.shortcuts.contains(&Shortcut::Jump));
        assert!(!old.shortcuts.contains(&Shortcut::View));
        assert!(!old.shortcuts.contains(&Shortcut::Calendar));
        assert_eq!(old.shortcuts.len(), if enabled { 8 } else { 0 });
        old.save(&file).unwrap();
        assert_eq!(Config::load(&file).unwrap(), old);
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn normalized_search_keeps_original_spelling() {
    let apps = [
        App::new("/Calculator.app".into(), "計算機".into()),
        App::new("/Safari.app".into(), "Safari".into()),
    ];
    for q in ["デンタク", "でんたく", "ＣａｌＣ", " ｃａｌｃ "] {
        assert_eq!(search(&apps, q), apps[..1]);
    }
    for q in ["さふぁり", "ＳＡＦＡＲＩ", "サファリ"] {
        assert_eq!(search(&apps, q), apps[1..]);
    }
    assert_eq!(apps[1].name, "Safari");
}
