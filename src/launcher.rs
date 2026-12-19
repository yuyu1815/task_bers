//! The app index and menu layout use the same grouping for painting, scrolling,
//! keyboard navigation and letter jumps. No window titles or query history here.
use crate::model::App;
use std::collections::BTreeMap;

pub const HEADINGS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZあかさたなはまやらわ他";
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
/// Follow the four-column alphabet grid, skipping empty categories.
/// Horizontal traversal also works with Tab. Vertical traversal stays in
/// the current column when possible.
pub fn step_letter(rows: &[Row], current: Option<char>, code: u16) -> Option<char> {
    let letters: Vec<_> = HEADINGS
        .chars()
        .enumerate()
        .filter(|(_, c)| rows.contains(&Row::Header(*c)))
        .collect();
    let back = matches!(code, 123 | 126 | BACK_TAB);
    let step = |values: &[(usize, char)]| {
        let i = values.iter().position(|&(_, c)| Some(c) == current);
        let next = match (i, back) {
            (None, false) => values.first(),
            (None, true) => values.last(),
            (Some(i), true) => values.get((i + values.len() - 1) % values.len()),
            (Some(i), false) => values.get((i + 1) % values.len()),
        };
        next.map(|&(_, c)| c)
    };
    if matches!(code, 125 | 126)
        && let Some((col, _)) = letters.iter().find(|(_, c)| Some(*c) == current)
    {
        let vertical: Vec<_> = letters
            .iter()
            .copied()
            .filter(|(pos, _)| pos % 4 == col % 4)
            .collect();
        if vertical.len() > 1 {
            return step(&vertical);
        }
    }
    step(&letters)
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

pub fn groups(width: f64) -> usize {
    ((width / GRID).floor() as usize).saturating_sub(1)
}

/// A tile group contains three columns and two rows. Widening the
/// launcher moves whole groups to the right without changing pin order.
pub fn tile_cell(index: usize, groups: usize) -> (usize, usize) {
    let groups = groups.max(1);
    let block = index / 6;
    (
        (block % groups) * 3 + index % 3,
        (block / groups) * 2 + (index / 3) % 2,
    )
}
pub fn tile_index(x: usize, y: usize, groups: usize) -> Option<usize> {
    (x < groups * 3).then(|| (y / 2 * groups + x / 3) * 6 + y % 2 * 3 + x % 3)
}
pub fn tile_height(count: usize, groups: usize) -> usize {
    let capacity = 6 * groups.max(1);
    2 * (count / capacity) + (count % capacity).div_ceil(3).min(2)
}
pub fn tile_rows(height: f64) -> usize {
    // 8pt margin, 40pt heading, then an extra heading every two rows.
    let pairs = ((height - 8.).max(0.) / 244.).floor() as usize;
    (pairs * 2 + usize::from(height >= 148. + 244. * pairs as f64)).max(1)
}
pub fn start_dimensions(c: &crate::model::Config, width: f64, height: f64) -> (f64, f64) {
    let n = usize::from(c.start_groups)
        .min(groups(width))
        .min(c.tiles.len().div_ceil(6).max(1));
    (
        (GRID * (n + 1) as f64).min(width),
        f64::from(c.start_height)
            .clamp(304., height.max(304.))
            .min(height),
    )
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
    pub fn next(self, code: u16, tiles: usize, groups: usize) -> Self {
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
            (123..=126, Tile(i)) => {
                let (x, y) = tile_cell(i, groups);
                if code == 123 && x == 0 {
                    return List;
                }
                let (next_x, next_y) = match code {
                    123 => (x - 1, y),
                    124 => (x + 1, y),
                    125 => (x, y + 1),
                    _ => (x, y.saturating_sub(1)),
                };
                tile_index(next_x, next_y, groups)
                    .filter(|j| *j < tiles)
                    .map(Tile)
                    .unwrap_or(self)
            }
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
    assert_eq!(Idle.next(48, 9, 1).next(48, 9, 1), Tile(0));
    assert_eq!(Tile(0).next(125, 4, 1).next(124, 4, 1), Tile(3));
    assert_eq!(Tile(3).next(123, 4, 1), List);
    assert_eq!(List.next(48, 0, 1), Rail(0));
    assert_eq!(Rail(0).next(BACK_TAB, 0, 1), List);
    assert_eq!(Rail(0).next(126, 0, 1), Rail(5));
    assert_eq!(Rail(5).next(125, 0, 1), Rail(0));
    for count in 1..32 {
        for i in 0..count {
            for code in [123, 124, 125, 126, 48, BACK_TAB] {
                if let Tile(k) = Tile(i).next(code, count, 1) {
                    assert!(k < count);
                }
            }
        }
    }
}

#[test]
fn widened_tiles_and_keyboard_follow_the_same_grid() {
    use Focus::*;
    for groups in 1..=6 {
        for count in 0..86 {
            let mut height = 0;
            for i in 0..count {
                let (x, y) = tile_cell(i, groups);
                height = height.max(y + 1);
                assert_eq!(tile_index(x, y, groups), Some(i));
            }
            assert_eq!(height, tile_height(count, groups));
        }
    }
    assert_eq!(Tile(2).next(124, 9, 2), Tile(6));
    assert_eq!(Tile(6).next(123, 9, 2), Tile(2));
    assert_eq!(Tile(3).next(125, 13, 2), Tile(12));
}

#[test]
fn alphabet_skips_empty_headings_and_wraps() {
    let rows = [Row::Header('A'), Row::Header('C'), Row::Header('I')];
    assert_eq!(step_letter(&rows, Some('A'), 124), Some('C'));
    assert_eq!(step_letter(&rows, Some('A'), 125), Some('I'));
    assert_eq!(step_letter(&rows, Some('A'), BACK_TAB), Some('I'));
    assert_eq!(step_letter(&rows, Some('I'), 48), Some('A'));
    assert_eq!(step_letter(&[], None, 125), None);
}
