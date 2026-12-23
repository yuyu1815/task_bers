use crate::model::{Config, Edge};

pub mod preview;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
pub fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    /// Global AppKit coordinates can land exactly on the upper and right
    /// display boundaries. Use only for the bar, never between adjacent cells.
    pub fn touches_bar(self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn inset(self, d: f64) -> Self {
        r(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d)
    }
    pub fn center(self, w: f64, h: f64) -> Self {
        r(
            self.x + ((self.w - w) / 2.).floor(),
            self.y + ((self.h - h) / 2.).floor(),
            w,
            h,
        )
    }
    pub fn at(self, x: f64, y: f64, w: f64, h: f64) -> Self {
        r(self.x + x, self.y + y, w, h)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Start,
    Search,
    View,
    App(usize),
    Settings,
    Overflow,
    Tray,
    Extra(usize),
    Network,
    Sound,
    Language,
    Clock,
    Actions,
    Desktop,
}
fn row_height(c: &Config) -> f64 {
    if c.small { 30. } else { 40. }
}
pub fn minimum_width(c: &Config) -> f64 {
    if c.small { 50. } else { 64. }
}
pub fn max_rows(c: &Config, s: Rect) -> u8 {
    ((s.h * 0.5 / row_height(c)).floor() as u8).clamp(1, 12)
}
pub fn max_width(c: &Config, s: Rect) -> f64 {
    (s.w * 0.5).min(s.w - 324.).max(minimum_width(c)).floor()
}
/// Screen coordinates are AppKit's (bottom-left), item coordinates are flipped.
pub fn frame(c: &Config, s: Rect, hidden: bool) -> Rect {
    let t = if hidden {
        2.
    } else if c.edge.vertical() {
        f64::from(c.vertical_width).clamp(minimum_width(c), max_width(c, s))
    } else {
        row_height(c) * f64::from(c.bar_rows.clamp(1, max_rows(c, s)))
    };
    match c.edge {
        Edge::Bottom => r(s.x, s.y, s.w, t),
        Edge::Top => r(s.x, s.y + s.h - t, s.w, t),
        Edge::Right => r(s.x + s.w - t, s.y, t, s.h),
        Edge::Left => r(s.x, s.y, t, s.h),
    }
}
pub fn popup(
    edge: Edge,
    bar: Rect,
    screen: Rect,
    anchor: Rect,
    w: f64,
    h: f64,
    start: bool,
) -> Rect {
    let x = if start {
        bar.x
    } else {
        bar.x + anchor.x + (anchor.w - w) / 2.
    };
    let y = if start {
        bar.y + bar.h - h
    } else {
        bar.y + bar.h - anchor.y - (anchor.h + h) / 2.
    };
    let (x, y) = match edge {
        Edge::Bottom => (x, bar.y + bar.h),
        Edge::Top => (x, bar.y - h),
        Edge::Left => (bar.x + bar.w, y),
        Edge::Right => (bar.x - w, y),
    };
    r(
        x.round().min(screen.x + screen.w - w).max(screen.x),
        y.round().min(screen.y + screen.h - h).max(screen.y),
        w,
        h,
    )
}

pub fn items(c: &Config, bar: Rect, count: usize) -> Vec<(Item, Rect)> {
    use Item::*;
    let v = c.edge.vertical();
    let len = if v { bar.h } else { bar.w };
    let rows = if v {
        1
    } else {
        (bar.h / row_height(c)).floor().max(1.) as usize
    };
    let cell = if v {
        40.
    } else if c.small {
        42.
    } else {
        50.
    };
    let slot = |a, b| {
        if v {
            r(0., a, bar.w, b)
        } else {
            r(a, 0., b, bar.h)
        }
    };
    let mut result = Vec::new();
    let mut end = len;
    let mut back = |item, size| {
        end -= size;
        result.push((item, slot(end, size)))
    };
    back(Desktop, 7.);
    // Give the start/search strip and at least one application room first.
    // Overflow belongs in the chevron, even for the usual system icons.
    let search_width = if c.search == crate::model::Search::Off || len < 380. {
        0.
    } else if c.search == crate::model::Search::Box && !v && !c.small && rows == 1 && len >= 900. {
        288.
    } else {
        44.
    };
    let left = if v { 44. } else { 48. }
        + search_width
        + if c.show_view && len >= 580. {
            if v { 40. } else { 48. }
        } else {
            0.
        };
    let reserved = if c.labels && !v { 136. } else { cell + 32. };
    let mut capacity = (len - left - reserved - 7.)
        .max(24.)
        .min((len * 0.47).max(180.));
    let sizes = c
        .tray
        .iter()
        .enumerate()
        .filter_map(|(i, entry)| {
            if !entry.enabled {
                return None;
            }
            let item = entry.source.item(i);
            let w = match item {
                Actions => {
                    if v {
                        34.
                    } else {
                        40.
                    }
                }
                Clock => {
                    if v {
                        48.
                    } else if c.small {
                        66.
                    } else {
                        74.
                    }
                }
                _ => {
                    if v {
                        30.
                    } else {
                        24.
                    }
                }
            };
            Some((item, w, c.tray_all || entry.visible))
        })
        .collect::<Vec<_>>();
    let need_more = sizes.iter().any(|x| !x.2) || sizes.iter().map(|x| x.1).sum::<f64>() > capacity;
    if need_more {
        capacity -= 24.;
    }
    for (item, w, visible) in sizes.into_iter().rev() {
        if visible && capacity >= w {
            back(item, w);
            capacity -= w;
        }
    }
    if need_more {
        back(Tray, 24.);
    }
    let mut x = 0.;
    let mut add = |item, size| {
        result.push((item, slot(x, size)));
        x += size
    };
    add(Start, if v { 44. } else { 48. });
    if search_width > 0. {
        add(Search, search_width);
    }
    if c.show_view && len >= 580. {
        add(View, if v { 40. } else { 48. });
    }
    let width = if c.labels && !v {
        ((end - x) / count.div_ceil(rows).max(1) as f64)
            .floor()
            .clamp(104., 176.)
    } else {
        cell
    };
    let over = count > rows * (((end - x) / width).floor() as usize);
    let available = end - x - if over { 32. } else { 0. };
    let columns = (available / width).floor() as usize;
    for i in 0..count.min(rows * columns) {
        let mut cell = slot(x + (i % columns) as f64 * width, width);
        if rows > 1 {
            cell.h = row_height(c);
            cell.y = (i / columns) as f64 * cell.h;
        }
        result.push((App(i), cell));
    }
    if over {
        result.push((Overflow, slot(x + columns as f64 * width, 32.)))
    }
    result
}

/// A settings window is owned by the bar. It must never turn into a pin,
/// a running process, or a candidate for the app termination menu. Give it
/// the last visible task slot and leave displaced applications in Overflow.
pub fn task_buttons(c: &Config, bar: Rect, apps: usize, settings: bool) -> Vec<(Item, Rect)> {
    let mut cells = items(c, bar, apps + usize::from(settings));
    if settings
        && let Some((button, _)) = cells
            .iter_mut()
            .rev()
            .find(|(i, _)| matches!(i, Item::App(_)))
    {
        *button = Item::Settings;
    }
    cells
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_task_does_not_create_or_renumber_applications() {
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            for labels in [true, false] {
                for n in [0, 2, 18, 120] {
                    let c = Config {
                        edge,
                        labels,
                        ..Config::default()
                    };
                    let bar = frame(&c, r(-1024., 0., 1024., 720.), false);
                    let cells = task_buttons(&c, bar, n, true);
                    let apps = cells
                        .iter()
                        .filter_map(|(i, _)| match i {
                            Item::App(i) => Some(*i),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(apps, (0..apps.len()).collect::<Vec<_>>());
                    assert!(apps.len() <= n);
                    assert_eq!(
                        cells.iter().any(|(i, _)| *i == Item::Overflow),
                        apps.len() < n
                    );
                    let prev = apps.last().map(|i| Item::App(*i));
                    assert_eq!(navigate(&cells, prev, false, false), Some(Item::Settings));
                    assert_eq!(task_buttons(&c, bar, n, false), items(&c, bar, n));
                }
            }
        }
    }
    #[test]
    fn layout_fits() {
        for len in [320., 400., 600., 768., 900., 1024., 1920., 2560.] {
            for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
                for labels in [false, true] {
                    let screen = r(-len, 80., len, len);
                    let c = Config {
                        edge,
                        labels,
                        ..Config::default()
                    };
                    let bar = frame(&c, screen, false);
                    for n in [0, 1, 5, 50, 200] {
                        let cells = items(&c, bar, n);
                        for (i, (_, a)) in cells.iter().enumerate() {
                            assert!(
                                a.x >= 0. && a.y >= 0. && a.x + a.w <= bar.w && a.y + a.h <= bar.h
                            );
                            assert!(
                                cells
                                    .iter()
                                    .skip(i + 1)
                                    .all(|(_, b)| !b.contains(a.x, a.y) && !a.contains(b.x, b.y))
                            );
                            let p = popup(edge, bar, screen, *a, 220., 200., false);
                            assert!(
                                p.x >= screen.x
                                    && p.y >= screen.y
                                    && p.x + p.w <= 0.
                                    && p.y + p.h <= screen.y + len
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod boundaries {
    use super::*;
    #[test]
    fn visible_strip_and_anchors() {
        let s = r(-1680., -1050., 1680., 1020.);
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            let c = Config {
                edge,
                ..Config::default()
            };
            let b = frame(&c, s, false);
            let hidden = frame(&c, s, true);
            let overlap = (hidden.x + hidden.w).min(s.x + s.w) - hidden.x.max(s.x);
            let height = (hidden.y + hidden.h).min(s.y + s.h) - hidden.y.max(s.y);
            assert_eq!(if edge.vertical() { overlap } else { height }, 2.);
            let start = popup(edge, b, s, Rect::default(), 650., 530., true);
            match edge {
                Edge::Left => assert_eq!(start.x, b.x + b.w),
                Edge::Right => assert_eq!(start.x + start.w, b.x),
                Edge::Bottom => assert_eq!(start.y, b.y + b.h),
                Edge::Top => assert_eq!(start.y + start.h, b.y),
            }
        }
    }
    #[test]
    fn overflow_preserves_pinned_order() {
        let c = Config::default();
        let bar = frame(&c, r(0., 0., 1280., 720.), false);
        let slots = items(&c, bar, 100);
        let visible = slots
            .iter()
            .filter_map(|(i, _)| if let Item::App(j) = i { Some(*j) } else { None })
            .collect::<Vec<_>>();
        assert_eq!(visible, (0..visible.len()).collect::<Vec<_>>());
        assert!(slots.iter().any(|(i, _)| *i == Item::Overflow));
        assert!(!items(&c, bar, 2).iter().any(|(i, _)| *i == Item::Overflow));
    }
}

/// Compare raw Quartz bounds in points. A maximized window that leaves a
/// menu bar visible must not be treated as a full-screen presentation.
pub fn covers_display(win: Rect, screen: Rect) -> bool {
    screen.w > 0.
        && screen.h > 0.
        && win.x <= screen.x + 1.
        && win.y <= screen.y + 1.
        && win.x + win.w >= screen.x + screen.w - 1.
        && win.y + win.h >= screen.y + screen.h - 1.
}

/// WindowServer reports top-left coordinates, in points. A zoomed window
/// may leave a small system tiling margin. A half-screen tile, or a window
/// separated from the bar by the Dock, must not make the bar disappear.
pub fn obscured_by_bar(window: Rect, visible: Rect, bar: Rect) -> bool {
    let margin = 12.;
    visible.w > 0.
        && visible.h > 0.
        && (window.x - visible.x).abs() <= margin
        && (window.y - visible.y).abs() <= margin
        && (window.x + window.w - visible.x - visible.w).abs() <= margin
        && (window.y + window.h - visible.y - visible.h).abs() <= margin
        && window.x.max(bar.x) + 1. < (window.x + window.w).min(bar.x + bar.w)
        && window.y.max(bar.y) + 1. < (window.y + window.h).min(bar.y + bar.h)
}

#[test]
fn hide_only_for_a_maximized_window_overlapping_the_configured_edge() {
    let visible = r(-1440., 28., 1440., 872.);
    for bar in [
        r(-1440., 860., 1440., 40.),
        r(-1440., 28., 1440., 40.),
        r(-1440., 28., 64., 872.),
        r(-64., 28., 64., 872.),
    ] {
        assert!(obscured_by_bar(visible, visible, bar));
        assert!(obscured_by_bar(visible.inset(8.), visible, bar));
        assert!(!obscured_by_bar(r(-720., 28., 720., 872.), visible, bar));
        assert!(!obscured_by_bar(visible.inset(60.), visible, bar));
        assert!(!obscured_by_bar(r(0., 28., 1440., 872.), visible, bar));
    }
    let dock = r(-1440., 28., 1440., 800.);
    assert!(!obscured_by_bar(dock, dock, r(-1440., 860., 1440., 40.)));
    let old: Config = serde_json::from_str(r#"{"fit_windows":false}"#).unwrap();
    assert!(old.hide_maximized && !old.fit_windows);
}
#[test]
fn fullscreen_only_for_the_covered_display() {
    let main = r(0., 0., 2560., 1440.);
    assert!(covers_display(main, main));
    assert!(!covers_display(r(0., 30., 2560., 1410.), main));
    assert!(!covers_display(r(-2560., 0., 2560., 1440.), main));
    assert!(!covers_display(main, Rect::default()));
}

/// The overview is bounded by the current display, even on a portrait screen.
pub fn view_grid(w: f64, h: f64, n: usize) -> (usize, usize) {
    let columns = (((w - 60.) / 260.).floor() as usize)
        .clamp(1, 5)
        .min(n.max(1));
    let rows = (((h - 130.) / 190.).floor() as usize)
        .clamp(1, 3)
        .min(n.max(1).div_ceil(columns));
    (columns, rows)
}
#[test]
fn overview_scales_and_pages() {
    assert_eq!(view_grid(1200., 760., 2), (2, 1));
    assert_eq!(view_grid(1440., 810., 6), (5, 2));
    assert_eq!(view_grid(1440., 810., 55), (5, 3));
    assert_eq!(view_grid(350., 640., 0), (1, 1));
}

pub fn navigate(
    cells: &[(Item, Rect)],
    current: Option<Item>,
    tray: bool,
    reverse: bool,
) -> Option<Item> {
    let mut targets = cells
        .iter()
        .filter_map(|(item, _)| {
            let visible = if tray {
                matches!(
                    item,
                    Item::Tray
                        | Item::Extra(_)
                        | Item::Network
                        | Item::Sound
                        | Item::Language
                        | Item::Clock
                        | Item::Actions
                )
            } else {
                matches!(item, Item::App(_) | Item::Settings | Item::Overflow)
            };
            visible.then_some(*item)
        })
        .collect::<Vec<_>>();
    // The tray is laid out from the far edge. Apps are emitted in pin order,
    // including when the second row starts again at the left.
    if tray != reverse {
        targets.reverse()
    }
    if targets.is_empty() {
        return None;
    }
    let i = targets
        .iter()
        .position(|item| Some(*item) == current)
        .map_or(0, |n| (n + 1) % targets.len());
    Some(targets[i])
}
#[test]
fn focus_follows_screen_order_and_wraps() {
    for edge in [Edge::Bottom, Edge::Left, Edge::Right, Edge::Top] {
        let c = Config {
            edge,
            ..Default::default()
        };
        let slots = items(&c, frame(&c, r(0., 0., 1440., 900.), false), 3);
        assert_eq!(navigate(&slots, None, false, false), Some(Item::App(0)));
        assert_eq!(
            navigate(&slots, Some(Item::App(2)), false, false),
            Some(Item::App(0))
        );
        assert_eq!(
            navigate(&slots, Some(Item::App(0)), false, true),
            Some(Item::App(2))
        );
        assert_eq!(navigate(&slots, None, true, false), Some(Item::Tray));
        assert_eq!(
            navigate(&slots, Some(Item::Tray), true, false),
            Some(Item::Network)
        );
        assert_eq!(
            navigate(&slots, Some(Item::Tray), true, true),
            Some(Item::Actions)
        );
    }
}

/// NSView's flipped bottom and right edges may be reported at the exact
/// extent of the frame. Keep the two screen corners clickable.
pub fn button_at(cells: &[(Item, Rect)], frame: Rect, x: f64, y: f64) -> Option<Item> {
    let x = if x == frame.w { x - 0.01 } else { x };
    let y = if y == frame.h { y - 0.01 } else { y };
    cells
        .iter()
        .find(|(_, b)| b.contains(x, y))
        .map(|(i, _)| *i)
}
#[test]
fn screen_corners_are_targets_but_dragging_beyond_cancels() {
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        let c = Config {
            edge,
            ..Default::default()
        };
        let bar = frame(&c, r(-1920., 0., 1920., 1080.), false);
        let strip = frame(&c, r(-1920., 0., 1920., 1080.), true);
        assert!(strip.touches_bar(strip.x, strip.y));
        assert!(strip.touches_bar(strip.x + strip.w, strip.y + strip.h));
        assert!(!strip.touches_bar(strip.x - 1., strip.y));
        assert!(!strip.touches_bar(strip.x, strip.y + strip.h + 1.));
        let cells = items(&c, bar, 10);
        let x = if edge == Edge::Right { bar.w } else { 0. };
        let y = if edge == Edge::Bottom { bar.h } else { 0. };
        assert_eq!(button_at(&cells, bar, x, y), Some(Item::Start));
        assert_eq!(button_at(&cells, bar, bar.w, bar.h), Some(Item::Desktop));
        assert_eq!(button_at(&cells, bar, bar.w + 1., bar.h), None);
    }
}

pub fn near(a: Rect, b: Rect, tolerance: f64) -> bool {
    (a.x - b.x).abs() <= tolerance
        && (a.y - b.y).abs() <= tolerance
        && (a.w - b.w).abs() <= tolerance
        && (a.h - b.h).abs() <= tolerance
}

/// Quartz coordinates. Both ends of each axis must line up with the
/// display's work area or its midpoint, allowing for macOS tiling margins.
pub fn fit_tiled(window: Rect, visible: Rect, bar: Rect, edge: Edge) -> Option<Rect> {
    // Allow a 12 pt inset plus rounding. A gap can only be on the
    // inside of a tile, not 12 pt past the edge or halfway point.
    let inset = |gap: f64| (-2.0..=13.0).contains(&gap);
    let axis = |start: f64, length: f64, origin: f64, span: f64| {
        let end = start + length;
        let mid = origin + span / 2.;
        let first = inset(start - origin);
        let last = inset(origin + span - end);
        (first && (last || inset(mid - end)) || last && inset(start - mid)).then_some((first, last))
    };
    let (left, right) = axis(window.x, window.w, visible.x, visible.w)?;
    let (top, bottom) = axis(window.y, window.h, visible.y, visible.h)?;
    if left && right && top && bottom {
        return None;
    }
    let x2 = window.x + window.w;
    let y2 = window.y + window.h;
    if window.x.max(bar.x) >= x2.min(bar.x + bar.w) || window.y.max(bar.y) >= y2.min(bar.y + bar.h)
    {
        return None;
    }
    let mut next = window;
    match edge {
        Edge::Bottom if bottom => next.h = bar.y - window.y,
        Edge::Right if right => next.w = bar.x - window.x,
        Edge::Left if left => {
            next.x = bar.x + bar.w;
            next.w = x2 - next.x;
        }
        Edge::Top if top => {
            next.y = bar.y + bar.h;
            next.h = y2 - next.y;
        }
        _ => return None,
    }
    (next.w >= 320. && next.h >= 200.).then_some(next)
}

#[test]
fn bottom_bar_only_trims_overlapping_halves_and_quarters() {
    let visible = r(-1440., 28., 1440., 872.);
    let bar = r(-1440., 860., 1440., 40.);
    for tile in [
        r(-1440., 28., 720., 872.),
        r(-720., 28., 720., 872.),
        r(-1440., 464., 720., 436.),
        r(-720., 464., 720., 436.),
        r(-1428., 40., 702., 848.),
        r(-714., 470., 702., 418.),
    ] {
        let expected = Rect {
            h: bar.y - tile.y,
            ..tile
        };
        assert_eq!(fit_tiled(tile, visible, bar, Edge::Bottom), Some(expected));
        assert_eq!(fit_tiled(expected, visible, bar, Edge::Bottom), None);
    }
}

#[test]
fn tiles_exclude_non_overlapping_custom_maximized_and_other_displays() {
    let visible = r(-1440., 28., 1440., 872.);
    let bar = r(-1440., 860., 1440., 40.);
    for window in [
        r(-1440., 28., 720., 436.),
        r(-720., 28., 720., 436.),
        r(-1250., 180., 720., 720.),
        r(-1440., 28., 640., 872.),
        r(-1440., 28., 732., 872.), // crosses the midpoint instead of leaving a gap
        r(-732., 28., 732., 872.),
        r(-720., 100., 720., 800.),
        r(0., 28., 720., 872.),
        r(-1440., 900., 720., 872.),
        visible,
        visible.inset(12.),
        r(-1440., 0., 1440., 900.),
    ] {
        assert_eq!(
            fit_tiled(window, visible, bar, Edge::Bottom),
            None,
            "{window:?}"
        );
    }
    // A bottom Dock already reserves this strip.
    let dock = Rect { h: 800., ..visible };
    assert_eq!(
        fit_tiled(Rect { w: 720., ..dock }, dock, bar, Edge::Bottom),
        None
    );
}

#[test]
fn each_edge_trims_only_its_side_and_respects_the_minimum_size() {
    let visible = r(100., -900., 1200., 800.);
    let left = r(100., -900., 600., 800.);
    let right = r(700., -900., 600., 800.);
    let bottom = r(100., -500., 1200., 400.);
    for (edge, tile, bar, expected) in [
        (
            Edge::Left,
            left,
            r(100., -900., 64., 800.),
            r(164., -900., 536., 800.),
        ),
        (
            Edge::Right,
            right,
            r(1236., -900., 64., 800.),
            r(700., -900., 536., 800.),
        ),
        (
            Edge::Top,
            left,
            r(100., -900., 1200., 40.),
            r(100., -860., 600., 760.),
        ),
        (
            Edge::Bottom,
            bottom,
            r(100., -140., 1200., 40.),
            r(100., -500., 1200., 360.),
        ),
    ] {
        assert_eq!(fit_tiled(tile, visible, bar, edge), Some(expected));
        assert_eq!(fit_tiled(expected, visible, bar, edge), None);
    }
    for w in [280., 281.] {
        let bar = r(100., -900., w, 800.);
        assert_eq!(
            fit_tiled(left, visible, bar, Edge::Left).is_some(),
            w == 280.
        );
    }
    for h in [200., 201.] {
        let bar = r(100., -100. - h, 1200., h);
        assert_eq!(
            fit_tiled(bottom, visible, bar, Edge::Bottom).is_some(),
            h == 200.
        );
    }
}

/// AX and Quartz both use top-left coordinates. Only a window filling the
/// system's own visible work area is eligible, never a custom size or a
/// window on another screen. Subtract only the overlapping strip.
pub fn fit_maximized(window: Rect, visible: Rect, bar: Rect, edge: Edge) -> Option<Rect> {
    if !near(window, visible, 2.) {
        return None;
    }
    let mut next = visible;
    let x = (visible.x + visible.w).min(bar.x + bar.w) - visible.x.max(bar.x);
    let y = (visible.y + visible.h).min(bar.y + bar.h) - visible.y.max(bar.y);
    if x <= 1. || y <= 1. {
        return None;
    }
    if edge.vertical() {
        if y + 2. < visible.h || x > bar.w {
            return None;
        }
        if edge == Edge::Left {
            next.x += x;
        }
        next.w -= x;
    } else {
        if x + 2. < visible.w || y > bar.h {
            return None;
        }
        if edge == Edge::Top {
            next.y += y;
        }
        next.h -= y;
    }
    (next.w >= 320. && next.h >= 200.).then_some(next)
}
#[test]
fn fit_only_overlapping_maximized_windows() {
    let max = r(-1680., 30., 1680., 1020.);
    for (side, bar, expected) in [
        (
            Edge::Bottom,
            r(-1680., 1010., 1680., 40.),
            r(-1680., 30., 1680., 980.),
        ),
        (
            Edge::Top,
            r(-1680., 30., 1680., 40.),
            r(-1680., 70., 1680., 980.),
        ),
        (
            Edge::Left,
            r(-1680., 30., 64., 1020.),
            r(-1616., 30., 1616., 1020.),
        ),
        (
            Edge::Right,
            r(-64., 30., 64., 1020.),
            r(-1680., 30., 1616., 1020.),
        ),
    ] {
        assert_eq!(fit_maximized(max, max, bar, side), Some(expected));
        assert_eq!(fit_maximized(expected, max, bar, side), None);
        assert_eq!(fit_maximized(max.inset(15.), max, bar, side), None);
        assert_eq!(
            fit_maximized(r(0., 30., 1680., 1020.), max, bar, side),
            None
        );
        assert_eq!(
            fit_maximized(r(-1680., 0., 1680., 1050.), max, bar, side),
            None
        );
    }
    let dock = r(-1680., 30., 1680., 956.);
    assert_eq!(
        fit_maximized(dock, dock, r(-1680., 1010., 1680., 40.), Edge::Bottom),
        None
    );
}

/// Place a Quartz window on a flipped AppKit panel. Clip naturally at that
/// display's edges, even for a window spanning more than one screen.
pub fn peek_rect(primary_height: f64, screen: Rect, window: Rect) -> Option<Rect> {
    let local = r(
        window.x - screen.x,
        window.y - (primary_height - screen.y - screen.h),
        window.w,
        window.h,
    );
    let overlap = local.w > 0.
        && local.h > 0.
        && local.x < screen.w
        && local.x + local.w > 0.
        && local.y < screen.h
        && local.y + local.h > 0.;
    overlap.then_some(local)
}
#[test]
fn peek_respects_menu_bars_and_negative_displays() {
    let s = r(0., 0., 1440., 870.);
    let w = r(130., 50., 800., 440.);
    assert_eq!(peek_rect(900., s, w), Some(r(130., 20., 800., 440.)));
    let left = r(-1680., 0., 1680., 1020.);
    assert_eq!(peek_rect(900., left, w), None);
    assert_eq!(
        peek_rect(900., left, r(-1450., -90., 700., 520.)),
        Some(r(230., 30., 700., 520.))
    );
    assert!(peek_rect(900., s, r(-40., 30., 80., 90.)).is_some());
}

/// Choose the display holding most of this window. A neighboring display
/// may start above or to the left of the primary display.
pub fn peek_display(
    primary_height: f64,
    displays: impl IntoIterator<Item = Rect>,
    window: Rect,
) -> Option<(Rect, Rect)> {
    displays
        .into_iter()
        .filter_map(|screen| {
            let local = peek_rect(primary_height, screen, window)?;
            let w = (local.x + local.w).min(screen.w) - local.x.max(0.);
            let h = (local.y + local.h).min(screen.h) - local.y.max(0.);
            Some((w * h, screen, local))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, screen, local)| (screen, local))
}
#[test]
fn peek_selects_display_with_largest_coverage() {
    let left = r(-1440., 0., 1440., 870.);
    let main = r(0., 0., 1440., 870.);
    let (target, _) = peek_display(900., [main, left], r(-110., 50., 170., 300.)).unwrap();
    assert_eq!(target, left);
    assert_eq!(
        peek_display(900., [main, left], r(2000., 0., 80., 90.)),
        None
    );
}

#[cfg(test)]
mod sizing {
    use super::*;
    #[test]
    fn old_unlocked_settings_do_not_enable_bar_dragging() {
        let screen = r(-1200., -50., 1200., 800.);
        let mut c: Config = serde_json::from_str(
            r#"{"locked":false,"bar_rows":2,"vertical_width":127,"display":9}"#,
        )
        .unwrap();
        assert_eq!(frame(&c, screen, false), r(-1200., -50., 1200., 80.));
        for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            c.edge = edge;
            c.locked = false;
            let bar = frame(&c, screen, false);
            c.locked = true;
            assert_eq!(frame(&c, screen, false), bar);
            assert_eq!(c.display, 9);
            if edge.vertical() {
                assert_eq!(bar.w, 127.);
            } else {
                assert_eq!(bar.h, 80.);
            }
        }
    }
    #[test]
    fn saved_sizes_are_bounded_on_a_smaller_screen() {
        let screen = r(0., 0., 1200., 800.);
        let mut c = Config {
            bar_rows: 12,
            vertical_width: 1200,
            ..Default::default()
        };
        assert_eq!(frame(&c, screen, false).h, 400.);
        c.edge = Edge::Left;
        assert_eq!(frame(&c, screen, false).w, 600.);
        assert_eq!((c.bar_rows, c.vertical_width), (12, 1200));
    }
    #[test]
    fn overflowing_rows_preserve_focus_and_all_hit_targets() {
        for len in [390., 660., 768., 896., 1200., 1920.] {
            for edge in [Edge::Top, Edge::Bottom] {
                for (small, labels) in [(false, false), (true, false), (false, true), (true, true)]
                {
                    let mut c = Config {
                        edge,
                        small,
                        labels,
                        ..Default::default()
                    };
                    for bar_rows in [2, 3, 10] {
                        c.bar_rows = bar_rows;
                        let frame = frame(&c, r(-len, 0., len, 720.), false);
                        let cells = items(&c, frame, 500);
                        let mut last = None;
                        for (item, b) in &cells {
                            assert_eq!(
                                button_at(&cells, frame, b.x + b.w / 2., b.y + b.h / 2.),
                                Some(*item)
                            );
                            assert!(b.x + b.w <= frame.w && b.y + b.h <= frame.h);
                            if matches!(item, Item::App(_) | Item::Overflow) {
                                assert_eq!(navigate(&cells, last, false, false), Some(*item));
                                last = Some(*item);
                            }
                        }
                        assert_eq!(last, Some(Item::Overflow));
                    }
                }
            }
        }
    }
}

/// Move up/down in a ragged grid, wrapping within the same column.
pub fn vertical_neighbor(i: usize, n: usize, cols: usize, up: bool) -> usize {
    if n == 0 {
        return 0;
    }
    let i = i.min(n - 1);
    let cols = cols.max(1);
    if up {
        i.checked_sub(cols)
            .unwrap_or_else(|| i + ((n - 1 - i) / cols) * cols)
    } else if i + cols < n {
        i + cols
    } else {
        i % cols
    }
}
pub fn grid_offset(current: usize, selected: usize, cols: usize, rows: usize) -> usize {
    let row = selected / cols;
    (current / cols)
        .min(row)
        .max((row + 1).saturating_sub(rows))
        * cols
}
#[test]
fn task_view_keeps_columns_on_a_partial_last_row() {
    assert_eq!(vertical_neighbor(10, 16, 5, false), 15);
    assert_eq!(grid_offset(0, 15, 5, 3), 5);
    for n in 1..=53 {
        for cols in 1..=5 {
            for i in 0..n {
                let next = vertical_neighbor(i, n, cols, false);
                assert!(next < n);
                assert_eq!(next % cols, i % cols);
                assert_eq!(vertical_neighbor(next, n, cols, true), i);
                let offset = grid_offset(0, next, cols, 3);
                assert_eq!(offset % cols, 0);
                assert!((offset..offset + 3 * cols).contains(&next));
            }
        }
    }
}
