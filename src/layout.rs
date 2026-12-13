use crate::model::{Config, Edge};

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
    Overflow,
    Tray,
    Network,
    Sound,
    Language,
    Clock,
    Actions,
    Desktop,
}
pub fn thickness(c: &Config) -> f64 {
    if c.edge.vertical() {
        if c.small { 50. } else { 64. }
    } else if c.small {
        30.
    } else {
        40.
    }
}
/// Screen coordinates here are AppKit's (bottom-left), item coordinates are flipped.
pub fn frame(c: &Config, s: Rect, hidden: bool) -> Rect {
    let t = if hidden { 2. } else { thickness(c) };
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
    if len >= 480. {
        back(Actions, if v { 34. } else { 46. })
    }
    back(
        Clock,
        if v {
            48.
        } else if c.small {
            72.
        } else {
            90.
        },
    );
    if len >= 720. {
        back(Language, if v { 30. } else { 32. });
    }
    if len >= 540. {
        back(Sound, if v { 32. } else { 30. })
    }
    if len >= 660. {
        back(Network, if v { 30. } else { 24. });
    }
    back(Tray, 26.);
    let mut x = 0.;
    let mut add = |item, size| {
        result.push((item, slot(x, size)));
        x += size
    };
    add(Start, if v { 44. } else { 48. });
    if c.search != crate::model::Search::Off && len >= 380. {
        add(
            Search,
            if c.search == crate::model::Search::Box && !v && !c.small && len >= 900. {
                288.
            } else {
                44.
            },
        );
    }
    if c.show_view && len >= 580. {
        add(View, if v { 40. } else { 48. });
    }
    let width = if c.labels && !v {
        ((end - x) / count.max(1) as f64).floor().clamp(104., 176.)
    } else {
        cell
    };
    let over = width * count as f64 > end - x;
    let limit = end - if over { 32. } else { 0. };
    for i in 0..count {
        if x + width > limit {
            break;
        }
        result.push((App(i), slot(x, width)));
        x += width;
    }
    if over {
        result.push((Overflow, slot(x, 32.)))
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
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
        .filter_map(|(item, b)| {
            let visible = if tray {
                matches!(
                    item,
                    Item::Tray
                        | Item::Network
                        | Item::Sound
                        | Item::Language
                        | Item::Clock
                        | Item::Actions
                )
            } else {
                matches!(item, Item::App(_) | Item::Overflow)
            };
            visible.then_some((*item, b.x + b.y))
        })
        .collect::<Vec<_>>();
    targets.sort_by(|a, b| a.1.total_cmp(&b.1));
    if reverse {
        targets.reverse()
    }
    if targets.is_empty() {
        return None;
    }
    let i = targets
        .iter()
        .position(|(item, _)| Some(*item) == current)
        .map_or(0, |n| (n + 1) % targets.len());
    Some(targets[i].0)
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
