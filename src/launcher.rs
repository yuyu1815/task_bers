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
