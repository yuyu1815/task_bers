//! The app index and menu layout use the same grouping for painting, scrolling,
//! keyboard navigation and letter jumps. No window titles or query history here.
use crate::model::App;
use std::collections::BTreeMap;

pub const HEADINGS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZあかさたなはまやらわ他";
pub const MENU_WIDTH: f64 = 648.;
pub const MENU_HEIGHT: f64 = 638.;
pub const RAIL: f64 = 48.;
pub const GRID: f64 = 324.;
pub const ROW: f64 = 36.;

pub fn heading(name: &str) -> char {
    let Some(c) = name.trim().chars().next() else {
        return '#';
    };
    let c = match c {
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap(),
        'Ａ'..='Ｚ' => char::from_u32(c as u32 - 0xfee0).unwrap(),
        'ａ'..='ｚ' => char::from_u32(c as u32 - 0xfee0).unwrap(),
        _ => c,
    };
    match c {
        'a'..='z' | 'A'..='Z' => c.to_ascii_uppercase(),
        'ぁ'..='お' | 'ゔ' => 'あ',
        'か'..='ご' | 'ゕ' | 'ゖ' => 'か',
        'さ'..='ぞ' => 'さ',
        'た'..='ど' => 'た',
        'な'..='の' => 'な',
        'は'..='ぽ' => 'は',
        'ま'..='も' => 'ま',
        'ゃ'..='よ' => 'や',
        'ら'..='ろ' => 'ら',
        'ゎ'..='ん' => 'わ',
        _ if c.is_alphabetic() => '他',
        _ => '#',
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Added,
    Fold,
    Header(char),
    App(usize),
}
pub fn index(apps: &[App]) -> Vec<Row> {
    let mut groups = BTreeMap::<char, Vec<usize>>::new();
    for (i, a) in apps.iter().enumerate() {
        groups.entry(heading(&a.name)).or_default().push(i);
    }
    let mut rows = Vec::with_capacity(apps.len() + groups.len());
    for h in HEADINGS.chars() {
        if let Some(mut items) = groups.remove(&h) {
            items.sort_by_cached_key(|i| apps[*i].name.to_lowercase());
            rows.push(Row::Header(h));
            rows.extend(items.into_iter().map(Row::App));
        }
    }
    rows
}

pub fn with_added(apps: &[App], added: &[usize], expanded: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut items = added.iter().copied().filter(|i| *i < apps.len()).peekable();
    if items.peek().is_some() {
        rows.push(Row::Added);
        rows.extend(
            items
                .take(if expanded { usize::MAX } else { 3 })
                .map(Row::App),
        );
        if added.len() > 3 {
            rows.push(Row::Fold);
        }
    }
    rows.extend(index(apps));
    rows
}

pub fn tile_rows(height: f64) -> usize {
    let room = (height - 44.).max(0.);
    let gap = if room >= 3. * 104. + 40. { 40. } else { 0. };
    (((room - gap) / 104.).floor() as usize)
        .max(1)
        .min(if gap == 0. { 2 } else { usize::MAX })
}

pub fn move_tile(tiles: &mut Vec<String>, path: String, to: usize) {
    tiles.retain(|p| *p != path);
    tiles.insert(to.min(tiles.len()), path);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_kana_latin_numbers_and_kanji_without_losing_apps() {
        let apps = [
            "音楽",
            "3D",
            "Acorn",
            "あいう",
            "ガイド",
            "apple",
            "メモ",
            "電卓",
            "ばら",
            "Ｗord",
            "ヴァイオリン",
        ]
        .map(|name| App::new(format!("/{name}.app"), name.into()));
        let rows = index(&apps);
        let labels: String = rows
            .iter()
            .filter_map(|r| {
                if let Row::Header(c) = r {
                    Some(c)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(labels, "#AWあかはま他");
        assert_eq!(rows.len(), apps.len() + labels.chars().count());
        for i in 0..apps.len() {
            assert_eq!(rows.iter().filter(|r| **r == Row::App(i)).count(), 1);
        }
    }
    #[test]
    fn added_section_has_three_slots_then_expands_but_does_not_remove_index_entries() {
        let apps =
            ["ABC", "DE", "メモ", "地図", "助手"].map(|n| App::new(format!("/{n}.app"), n.into()));
        let plain = index(&apps);
        assert_eq!(with_added(&apps, &[], false), plain);
        let added = [4, 2, 0, 1];
        let rows = with_added(&apps, &added, false);
        assert_eq!(
            &rows[..5],
            &[Row::Added, Row::App(4), Row::App(2), Row::App(0), Row::Fold]
        );
        assert_eq!(&rows[5..], plain);
        let rows = with_added(&apps, &added, true);
        assert_eq!(rows[4], Row::App(1));
        assert_eq!(&rows[6..], plain);
        assert!(!with_added(&apps, &added[..3], false).contains(&Row::Fold));
    }
    #[test]
    fn tile_moves_and_capacity() {
        let mut list = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        move_tile(&mut list, "a".into(), 2);
        move_tile(&mut list, "new".into(), 0);
        move_tile(&mut list, "a".into(), 99);
        assert_eq!(list, ["new", "b", "c", "a"]);
        assert_eq!(tile_rows(638.), 5);
        assert_eq!(tile_rows(400.), 3);
        assert_eq!(tile_rows(360.), 2);
        assert_eq!(tile_rows(128.), 1);
    }
}

pub const BACK_TAB: u16 = 0x100;

/// Focus moves between visible Start regions without taking the field
/// editor away from an IME. The list scrolls independently from the tiles.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Idle,
    List,
    Tile(usize),
    Rail(usize),
}
impl Focus {
    pub fn next(self, code: u16, tiles: usize) -> Self {
        use Focus::*;
        let first = if tiles > 0 { Tile(0) } else { Rail(0) };
        match (code, self) {
            (48, Idle | Rail(_)) | (BACK_TAB, Tile(_)) => List,
            (48, List) => first,
            (48, Tile(_)) | (BACK_TAB, List | Idle) => Rail(0),
            (BACK_TAB, Rail(_)) => {
                if tiles > 0 {
                    Tile(0)
                } else {
                    List
                }
            }
            (123, Idle | List) => Rail(0),
            (124, Rail(_)) => List,
            (124, Idle | List) if tiles > 0 => Tile(0),
            (123, Tile(i)) if i.is_multiple_of(3) => List,
            (123, Tile(i)) => Tile(i - 1),
            (124, Tile(i)) if i % 3 != 2 && i + 1 < tiles => Tile(i + 1),
            (125, Tile(i)) if i + 3 < tiles => Tile(i + 3),
            (126, Tile(i)) if i >= 3 => Tile(i - 3),
            (125, Rail(i)) => Rail((i + 1) % 6),
            (126, Rail(i)) => Rail((i + 5) % 6),
            (125 | 126, Idle) => List,
            _ => self,
        }
    }
}
#[test]
fn tab_and_arrows_stay_on_visible_tiles() {
    use Focus::*;
    assert_eq!(Idle.next(48, 9).next(48, 9), Tile(0));
    assert_eq!(Tile(0).next(125, 4).next(124, 4), Tile(3));
    assert_eq!(Tile(3).next(123, 4), List);
    assert_eq!(List.next(48, 0), Rail(0));
    assert_eq!(Rail(0).next(BACK_TAB, 0), List);
    assert_eq!(Rail(0).next(126, 0), Rail(5));
    assert_eq!(Rail(5).next(125, 0), Rail(0));
    for count in 1..32 {
        for i in 0..count {
            for code in [123, 124, 125, 126, 48, BACK_TAB] {
                if let Tile(k) = Tile(i).next(code, count) {
                    assert!(k < count);
                }
            }
        }
    }
}
