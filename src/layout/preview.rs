//! Keep thumbnails, hit targets and the keyboard's idea of a page together.
//! The popup stays anchored when switching pages, even if the last has one card.
use super::{Edge, Rect, r};
use std::ops::Range;

const MARGIN: f64 = 4.;
const PAGER: f64 = 32.;
const SIDE: f64 = 6.;
const HEADER: f64 = 32.;
const MAX_CARDS: usize = 12;

pub fn body(card: Rect) -> Rect {
    card.at(
        SIDE,
        HEADER,
        (card.w - SIDE * 2.).max(0.),
        (card.h - HEADER - SIDE).max(0.),
    )
}

pub fn close(card: Rect) -> Rect {
    let width = card.w.min(33.);
    card.at(card.w - width, 0., width, card.h.min(30.))
}

/// Fit without cropping or stretching. A missing AX size must never produce
/// infinite image coordinates or reserve a zero-width card.
pub fn fit(window: Rect, area: Rect) -> Rect {
    if !window.w.is_finite() || !window.h.is_finite() || window.w < 1. || window.h < 1. {
        return area;
    }
    let scale = (area.w / window.w).min(area.h / window.h);
    area.center(
        (window.w * scale).min(area.w),
        (window.h * scale).min(area.h),
    )
}

pub struct Strip {
    pub size: (f64, f64),
    pub cells: Vec<Rect>,
    starts: Vec<usize>,
}

impl Strip {
    pub fn new(
        edge: Edge,
        screen: Rect,
        bar: Rect,
        windows: impl IntoIterator<Item = Rect>,
    ) -> Self {
        let vertical = edge.vertical();
        let width = (screen.w - if vertical { bar.w } else { 0. })
            .floor()
            .max(1.);
        let height = (screen.h - if vertical { 0. } else { bar.h })
            .floor()
            .max(1.);
        let available = r(0., 0., width, height).inset(MARGIN);
        let windows: Vec<_> = windows.into_iter().collect();
        let mut strip = Self::pack(&windows, vertical, available);
        if strip.starts.len() > 1 {
            let area = r(0., 0., available.w, available.h - PAGER);
            strip = Self::pack(&windows, vertical, area);
        }
        // A short display can shrink the thumbnails enough to fit every
        // window in the second pass. Only reserve a footer when still needed.
        let paged = strip.starts.len() > 1;
        if paged {
            // Keep the page counters separate from both arrow buttons.
            strip.size.0 = strip.size.0.max(184.).min(available.w);
        }
        strip.place(vertical);
        if paged {
            strip.size.1 += PAGER;
        }
        strip.size.0 = (strip.size.0 + 2. * MARGIN).min(width);
        strip.size.1 = (strip.size.1 + 2. * MARGIN).min(height);
        strip
    }

    fn pack(windows: &[Rect], vertical: bool, area: Rect) -> Self {
        let mut strip = Self {
            size: (0., 0.),
            cells: Vec::with_capacity(windows.len()),
            starts: vec![0],
        };
        let max_w = area.w.max(1.);
        let max_h = area.h.max(1.);
        let limit = if vertical { max_h } else { max_w };
        // A horizontal bar shares the image height, a vertical one the
        // image width. Cap panoramas and tall documents independently.
        let bounds = if vertical { (216., 204.) } else { (272., 132.) };
        let frame = r(
            0.,
            0.,
            (max_w - 2. * SIDE).clamp(1., bounds.0),
            (max_h - HEADER - SIDE).clamp(1., bounds.1),
        );
        let mut used = 0.;
        for (i, &window) in windows.iter().enumerate() {
            let image = if window.w > 0. && window.h > 0. {
                fit(window, frame)
            } else {
                r(0., 0., 188., 108.)
            };
            let w = (image.w.round() + 2. * SIDE).max(108.).min(max_w);
            let h = (image.h.round() + HEADER + SIDE).max(94.).min(max_h);
            let length = if vertical { h } else { w };
            if used + length > limit || i - strip.starts.last().unwrap() == MAX_CARDS {
                strip.starts.push(i);
                used = 0.;
            }
            let cell = if vertical {
                r(0., used, w, h)
            } else {
                r(used, 0., w, h)
            };
            strip.size.0 = strip.size.0.max(cell.x + w);
            strip.size.1 = strip.size.1.max(cell.y + h);
            strip.cells.push(cell);
            used += length;
        }
        strip
    }

    fn place(&mut self, vertical: bool) {
        let (width, height) = self.size;
        for &first in &self.starts {
            let range = self.page(first);
            let Some(last) = self.cells[range.clone()].last().copied() else {
                continue;
            };
            let x = ((width - last.x - last.w) / 2.).floor();
            let y = ((height - last.y - last.h) / 2.).floor();
            for cell in &mut self.cells[range] {
                if vertical {
                    cell.x = MARGIN;
                    cell.y += MARGIN + y;
                    cell.w = width;
                } else {
                    cell.x += MARGIN + x;
                    cell.y = MARGIN;
                    cell.h = height;
                }
            }
        }
    }

    pub fn page(&self, index: usize) -> Range<usize> {
        let next = self.starts.partition_point(|&first| first <= index);
        self.starts[next - 1]..self.starts.get(next).copied().unwrap_or(self.cells.len())
    }

    pub fn scroll(&self, index: usize, amount: i32) -> usize {
        let page = self.page(index);
        if amount < 0 {
            self.page(page.start.saturating_sub(1)).start
        } else if amount > 0 && page.end < self.cells.len() {
            page.end
        } else {
            page.start
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout, model::Config};

    fn wide() -> Rect {
        r(0., 0., 1500., 810.)
    }
    fn tall() -> Rect {
        r(0., 0., 650., 1260.)
    }

    #[test]
    fn common_height_and_individual_widths_for_mixed_windows() {
        let screen = r(0., 0., 1200., 800.);
        let strip = Strip::new(Edge::Bottom, screen, Rect::default(), [wide(), tall()]);
        let [a, b] = [strip.cells[0], strip.cells[1]];
        assert_eq!(strip.page(0), 0..2);
        assert_eq!(a.h, b.h);
        assert!(a.w > 2. * b.w);
        assert_eq!(a.x + a.w, b.x);
        assert_eq!(strip.size.0, a.w + b.w + 2. * MARGIN);
        assert!(fit(tall(), body(b)).h >= 131.);
        let panorama = Strip::new(Edge::Top, screen, Rect::default(), [r(0., 0., 1800., 600.)]);
        assert!(panorama.size.1 < strip.size.1);
        let stack = Strip::new(Edge::Right, screen, Rect::default(), [wide(), tall()]);
        assert_eq!(stack.cells[0].w, stack.cells[1].w);
        assert!(stack.cells[0].h < stack.cells[1].h);
    }

    #[test]
    fn page_boundaries_follow_width_in_both_directions() {
        let screen = r(0., 0., 400., 720.);
        let frames = [wide(), tall(), wide(), wide(), tall(), tall(), tall()];
        let strip = Strip::new(Edge::Bottom, screen, Rect::default(), frames);
        assert_eq!(strip.page(1), 0..2);
        assert_eq!(strip.page(2), 2..3);
        assert_eq!(strip.scroll(0, 2), 2);
        assert_eq!(strip.scroll(2, -1), 0);
        assert_eq!(strip.scroll(2, 1), 3);
        assert_eq!(strip.scroll(0, -1), 0);
        assert_eq!(strip.scroll(5, 2), 5);
        assert_eq!(strip.page(6), 5..7);
    }

    #[test]
    fn short_displays_need_no_empty_pager() {
        let screen = r(0., 0., 400., 320.);
        let bar = r(0., 0., 400., 160.);
        let strip = Strip::new(Edge::Bottom, screen, bar, [wide(), wide()]);
        assert_eq!(strip.page(0), 0..2);
        let image = body(strip.cells[0]);
        assert!((image.h - fit(wide(), image).h).abs() < 1.);
        assert_eq!(strip.size.1, strip.cells[0].h + 2. * MARGIN);
    }

    #[test]
    fn cards_hits_and_footer_fit_at_all_screen_edges() {
        let windows: Vec<_> = [wide(), tall(), Rect::default(), r(0., 0., 2880., 210.)]
            .into_iter()
            .cycle()
            .take(67)
            .collect();
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for (w, h) in [(320., 320.), (600., 1024.), (1440., 800.), (5400., 1400.)] {
                let screen = r(-w, -200., w, h);
                let config = Config {
                    edge,
                    bar_rows: 8,
                    vertical_width: 230,
                    ..Config::default()
                };
                let bar = layout::frame(&config, screen, false);
                let strip = Strip::new(edge, screen, bar, windows.iter().copied());
                for anchor in [r(0., 0., 40., 40.), r(bar.w - 40., bar.h - 40., 40., 40.)] {
                    let pop =
                        layout::popup(edge, bar, screen, anchor, strip.size.0, strip.size.1, false);
                    assert!(pop.x >= screen.x && pop.y >= screen.y);
                    assert!(pop.x + pop.w <= screen.x + w && pop.y + pop.h <= screen.y + h);
                    assert!(
                        pop.x >= bar.x + bar.w
                            || pop.x + pop.w <= bar.x
                            || pop.y >= bar.y + bar.h
                            || pop.y + pop.h <= bar.y
                    );
                }
                for (i, &window) in windows.iter().enumerate() {
                    let page = strip.page(i);
                    assert!(page.contains(&i));
                    let cell = strip.cells[i];
                    let close = close(cell);
                    assert!(cell.contains(close.x, close.y));
                    assert!(cell.x >= MARGIN && cell.y >= MARGIN);
                    assert!(cell.x + cell.w <= strip.size.0 - MARGIN);
                    assert!(cell.y + cell.h <= strip.size.1 - MARGIN - PAGER);
                    let image = fit(window, body(cell));
                    assert!(image.w > 0. && image.h > 0.);
                    assert!(cell.contains(image.x, image.y));
                    assert!(!close.contains(image.x, image.y));
                    assert!(
                        page.clone()
                            .all(|j| j == i || !strip.cells[j].contains(cell.x, cell.y))
                    );
                    let next = strip.scroll(i, 1);
                    if page.end < windows.len() {
                        assert_eq!(next, page.end);
                        assert_eq!(strip.scroll(next, -1), page.start);
                    }
                }
            }
        }
    }
}
