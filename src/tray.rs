//! A notification-area item has a persistent identity and an independent
//! preferred location. A temporary lack of space never changes either.
use crate::{
    layout::{Item, Rect},
    model::Config,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Network,
    Sound,
    Language,
    Clock,
    Actions,
    Control,
    Bluetooth,
    Power,
    TenBar,
    App(String),
    Extra {
        bundle: String,
        path: String,
        identifier: String,
        name: String,
        #[serde(default)]
        menu: bool,
        // Anonymous items must be reselected after an app restart.
        #[serde(skip)]
        binding: u64,
    },
}
impl Source {
    pub fn app_path(&self) -> Option<&str> {
        match self {
            Self::App(path) | Self::Extra { path, .. } => Some(path),
            _ => None,
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Network => "ネットワーク",
            Self::Sound => "音量",
            Self::Language => "入力インジケーター",
            Self::Clock => "時計",
            Self::Actions => "アクション センター",
            Self::Control => "コントロール センター",
            Self::Bluetooth => "Bluetooth 設定",
            Self::Power => "電源",
            Self::TenBar => "TenBar 設定",
            Self::App(path) => Path::new(path)
                .file_stem()
                .and_then(|a| a.to_str())
                .unwrap_or("アプリ"),
            Self::Extra { name, .. } => name,
        }
        .to_owned()
    }
    pub fn glyph(&self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Sound => "sound",
            Self::Language => "keyboard",
            Self::Clock => "clock",
            Self::Actions => "actions",
            Self::Control => "settings",
            Self::Bluetooth => "bluetooth",
            Self::Power => "battery",
            Self::TenBar => "settings",
            _ => "app",
        }
    }
    pub fn item(&self, index: usize) -> Item {
        match self {
            Self::Network => Item::Network,
            Self::Sound => Item::Sound,
            Self::Language => Item::Language,
            Self::Clock => Item::Clock,
            Self::Actions => Item::Actions,
            _ => Item::Extra(index),
        }
    }
    pub fn same(&self, other: &Source) -> bool {
        match (self, other) {
            (
                Self::Extra {
                    bundle: a,
                    identifier: b,
                    ..
                },
                Self::Extra {
                    bundle: c,
                    identifier: d,
                    ..
                },
            ) => a == c && b == d,
            _ => self == other,
        }
    }
    pub fn binding(&self) -> u64 {
        match self {
            Self::Extra { binding, .. } => *binding,
            _ => 0,
        }
    }
    pub fn temporary(&self) -> bool {
        matches!(self,Self::Extra{identifier,..} if identifier=="session")
    }
    pub fn current(&self, other: &Source) -> bool {
        self.same(other)
            && self.app_path() == other.app_path()
            && (!self.temporary() || self.binding() != 0 && self.binding() == other.binding())
    }
    fn valid(&self) -> bool {
        if let Some(p) = self.app_path()
            && (!p.ends_with(".app") || !Path::new(p).is_absolute())
        {
            return false;
        }
        !matches!(self, Self::Extra{bundle,identifier,..} if bundle.is_empty() || !(identifier=="session" || identifier.starts_with("id:") && identifier.len()>3))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub source: Source,
    pub enabled: bool,
    pub visible: bool,
}
impl Entry {
    pub fn new(source: Source, visible: bool) -> Self {
        Self {
            source,
            enabled: true,
            visible,
        }
    }
}

pub fn defaults() -> Vec<Entry> {
    use Source::*;
    [
        TenBar, Bluetooth, Network, Sound, Language, Control, Clock, Actions,
    ]
    .into_iter()
    .map(|s| {
        let visible = !matches!(s, TenBar | Bluetooth);
        Entry::new(s, visible)
    })
    .collect()
}

/// Detect the presence of an internal battery at launch. A saved switch
/// state or order takes precedence when this source is already present.
pub fn power(entries: &mut Vec<Entry>, present: bool) {
    if !present {
        entries.retain(|e| e.source != Source::Power);
    } else if !entries.iter().any(|e| e.source == Source::Power) {
        let at = entries
            .iter()
            .position(|e| e.source == Source::Network)
            .unwrap_or(0);
        entries.insert(at, Entry::new(Source::Power, true));
    }
}

pub fn normalize(entries: &mut Vec<Entry>) {
    let mut cleaned: Vec<Entry> = Vec::new();
    // Keep the saved order and visibility choices in older files. The
    // new gear belongs next to the clock until the user moves it.
    if !entries.iter().any(|e| e.source == Source::Control)
        && let Some(clock) = entries
            .iter()
            .position(|e| e.source == Source::Clock && e.visible && e.enabled)
    {
        entries.insert(clock, Entry::new(Source::Control, true));
    }
    for entry in std::mem::take(entries).into_iter().chain(defaults()) {
        if entry.source.valid() && !cleaned.iter().any(|e| e.source.same(&entry.source)) {
            cleaned.push(entry)
        }
    }
    *entries = cleaned;
}
pub fn index(c: &Config, item: Item) -> Option<usize> {
    c.tray
        .iter()
        .enumerate()
        .position(|(i, e)| e.source.item(i) == item)
}
pub fn overflow(c: &Config, cells: &[(Item, Rect)]) -> Vec<usize> {
    c.tray
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let item = e.source.item(i);
            (e.enabled && !cells.iter().any(|(k, _)| *k == item)).then_some(i)
        })
        .collect()
}
pub fn insert(c: &mut Config, source: Source, visible: bool) -> usize {
    if let Some(i) = c.tray.iter().position(|e| e.source.same(&source)) {
        c.tray[i] = Entry::new(source, visible);
        return i;
    }
    let i = c
        .tray
        .iter()
        .position(|e| e.enabled && e.visible)
        .unwrap_or(c.tray.len());
    c.tray.insert(i, Entry::new(source, visible));
    i
}
/// Mouse drops use an insertion boundary, with the source still present.
/// Explicitly hiding one icon exits "show all", restoring other preferences.
pub fn move_to(c: &mut Config, from: usize, before: Option<usize>, visible: bool) {
    if from >= c.tray.len() {
        return;
    }
    if !visible {
        c.tray_all = false;
    }
    let mut entry = c.tray.remove(from);
    entry.visible = visible;
    entry.enabled = true;
    let at = before.map_or(from, |to| to.saturating_sub(usize::from(to > from)));
    c.tray.insert(at.min(c.tray.len()), entry);
}
/// The clock end has priority as a bar gets crowded. Grant an explicit
/// "show" request a place there only if its current position cannot fit.
pub fn reveal(c: &mut Config, i: usize, bar: Rect) {
    move_to(c, i, None, true);
    if i >= c.tray.len() {
        return;
    }
    let cells = crate::layout::items(c, bar, 0);
    if cells
        .iter()
        .any(|(item, _)| *item == c.tray[i].source.item(i))
    {
        return;
    }
    let mut before = c.tray.len();
    if let Some(first) = cells.iter().rev().find_map(|(item, _)| index(c, *item)) {
        before = first + 1;
    }
    move_to(c, i, Some(before), true);
    let at = before
        .saturating_sub(usize::from(before > i))
        .min(c.tray.len() - 1);
    if !crate::layout::items(c, bar, 0)
        .iter()
        .any(|(k, _)| *k == c.tray[at].source.item(at))
    {
        move_to(c, at, Some(c.tray.len()), true);
    }
}

pub fn grid(count: usize) -> (usize, usize) {
    let cols = (count as f64).sqrt().ceil().clamp(1., 6.) as usize;
    (cols, count.div_ceil(cols).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{items, r};
    #[test]
    fn old_preferences_gain_the_default_tray_and_bad_entries_are_removed() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(c.tray, defaults());
        let mut list = vec![
            Entry::new(Source::Clock, false),
            Entry::new(Source::App("bad".into()), true),
        ];
        normalize(&mut list);
        assert_eq!(list.len(), defaults().len());
        assert!(!list[0].visible);
    }
    #[test]
    fn control_center_is_migrated_once_and_respects_later_customization() {
        let mut old = defaults();
        old.retain(|e| e.source != Source::Control);
        normalize(&mut old);
        assert_eq!(old, defaults());
        let at = old
            .iter()
            .position(|e| e.source == Source::Control)
            .unwrap();
        old[at].visible = false;
        old[at].enabled = false;
        old.swap(at, 0);
        let saved = old.clone();
        normalize(&mut old);
        assert_eq!(old, saved);
    }
    #[test]
    fn moving_shortcuts_preserves_pins_and_does_not_duplicate_entries() {
        let mut c = Config::default();
        let pins = c.pins.clone();
        let app = Source::App("/Example.app".into());
        let i = insert(&mut c, app.clone(), true);
        insert(&mut c, app.clone(), true);
        assert_eq!(c.tray.len(), defaults().len() + 1);
        move_to(&mut c, i, Some(0), false);
        assert_eq!(c.tray[0].source, app);
        assert!(overflow(&c, &items(&c, r(0., 0., 1200., 40.), 1)).contains(&0));
        c.tray_all = true;
        assert!(overflow(&c, &items(&c, r(0., 0., 1200., 40.), 1)).is_empty());
        move_to(&mut c, 0, None, false);
        assert!(!c.tray_all);
        assert_eq!(c.pins, pins);
        let loaded: Config = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(loaded, c);
        assert_eq!(grid(7), (3, 3));
    }
}
#[test]
fn visible_and_overflow_partition_enabled_icons_on_every_edge() {
    use crate::{
        layout::{frame, items, r},
        model::Edge,
    };
    let mut c = Config::default();
    for i in 0..24 {
        insert(&mut c, Source::App(format!("/Example{i}.app")), true);
    }
    c.tray[0].enabled = false;
    let original = c.tray.clone();
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        c.edge = e;
        for len in [320., 480., 540., 719., 900., 1200., 2560.] {
            let fr = frame(&c, r(0., 0., len, len), false);
            let list = items(&c, fr, 14);
            let more = overflow(&c, &list);
            assert_eq!(
                list.iter().any(|(key, _)| *key == Item::Tray),
                !more.is_empty()
            );
            for (i, k) in c.tray.iter().enumerate() {
                let on_bar = list
                    .iter()
                    .filter(|(key, _)| *key == k.source.item(i))
                    .count();
                assert_eq!(
                    on_bar + usize::from(more.contains(&i)),
                    usize::from(k.enabled)
                );
            }
            for (i, (_, a)) in list.iter().enumerate() {
                assert!(a.x >= 0. && a.y >= 0. && a.x + a.w <= fr.w && a.y + a.h <= fr.h);
                assert!(
                    list[i + 1..]
                        .iter()
                        .all(|(_, b)| !a.contains(b.x, b.y) && !b.contains(a.x, a.y))
                );
            }
        }
    }
    assert_eq!(original, c.tray);
}

#[test]
fn battery_appearance_never_resets_the_placement() {
    let mut entries = defaults();
    power(&mut entries, true);
    entries
        .iter_mut()
        .find(|e| e.source == Source::Power)
        .unwrap()
        .enabled = false;
    let saved = entries.clone();
    power(&mut entries, true);
    assert_eq!(entries, saved);
    power(&mut entries, false);
    assert_eq!(entries, defaults());
}

#[test]
fn explicit_show_evicts_a_lower_priority_item_only_when_needed() {
    use crate::layout::{items, r};
    let mut c = Config::default();
    let frame = r(0., 0., 1200., 40.);
    let clock = index(&c, Item::Clock).unwrap();
    let old = c.tray.clone();
    reveal(&mut c, clock, frame);
    assert_eq!(old, c.tray);
    let mut id = 0;
    for i in 0..24 {
        id = insert(&mut c, Source::App(format!("/{i}.app")), true);
    }
    let app = c.tray[id].source.clone();
    assert!(overflow(&c, &items(&c, frame, 12)).contains(&id));
    reveal(&mut c, id, frame);
    let new = c.tray.iter().position(|e| e.source == app).unwrap();
    assert!(!overflow(&c, &items(&c, frame, 12)).contains(&new));
}

#[test]
fn anonymous_menu_items_require_reselection_across_launches() {
    let make = |path: &str, binding| Source::Extra {
        bundle: "example".into(),
        identifier: "session".into(),
        path: path.into(),
        name: "Example".into(),
        menu: true,
        binding,
    };
    let old = make("/Example.app", 893);
    let fresh = make("/Example.app", 894);
    let saved: Source = serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert!(old.current(&old));
    assert!(saved.same(&old) && !saved.current(&old) && !old.current(&fresh));
    assert_eq!(saved.binding(), 0);
    assert!(!old.current(&make("/Moved.app", 893)));
}
