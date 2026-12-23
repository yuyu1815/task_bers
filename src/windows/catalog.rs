//! Quartz supplies capture IDs, accessibility supplies per-window actions.
//! Match only within the owning process. Off-screen surfaces and floating
//! panels must be corroborated by AX before they become preview cards.
use super::{
    AXUIElementCreateApplication, AXUIElementSetMessagingTimeout, Ax, CFArrayGetCount,
    CFArrayGetValueAtIndex, CFEqual, CFRetain, CGWindowListCopyWindowInfo, Window, number, trusted,
    window_bounds,
};
use crate::mac::{array, get, string};
use objc2::{rc::Retained, runtime::AnyObject};
use std::collections::HashMap;
use tenbar::layout::near;

struct Surface {
    window: Window,
    onscreen: bool,
    normal: bool,
}

pub fn list(pid: i32) -> Vec<Window> {
    for_apps(&[pid]).remove(&pid).unwrap_or_default()
}

pub fn for_apps(pids: &[i32]) -> HashMap<i32, Vec<Window>> {
    let mut groups = HashMap::new();
    for &pid in pids {
        if pid > 0 {
            groups.entry(pid).or_insert_with(Vec::new);
        }
    }
    if groups.is_empty() {
        return HashMap::new();
    }
    let access = trusted();
    // Exclude desktop elements, including Finder's desktop background.
    // Without AX there is no safe way to identify an off-screen window.
    let options = if access { 16 } else { 16 | 1 };
    if let Some(wins) = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(options, 0)) } {
        for w in array(&wins) {
            let pid = number(&w, "kCGWindowOwnerPID") as i32;
            let Some(group) = groups.get_mut(&pid) else {
                continue;
            };
            let layer = number(&w, "kCGWindowLayer");
            if layer < 0. || (!access && layer != 0.) {
                continue;
            }
            let Some(frame) = window_bounds(&w) else {
                continue;
            };
            let id = if number(&w, "kCGWindowSharingState") > 0. {
                number(&w, "kCGWindowNumber") as u32
            } else {
                0
            };
            group.push(Surface {
                window: Window {
                    ax: None,
                    title: get(&w, "kCGWindowName").map_or_else(String::new, |s| string(&s)),
                    id,
                    minimized: false,
                    frame,
                },
                onscreen: !access || number(&w, "kCGWindowIsOnscreen") != 0.,
                normal: layer == 0.,
            });
        }
    }
    groups
        .into_iter()
        .map(|(pid, surfaces)| {
            let windows = if access && pid != std::process::id() as i32 {
                accessibility(pid)
            } else {
                Vec::new()
            };
            (pid, merge(windows, surfaces))
        })
        .collect()
}

fn accessibility(pid: i32) -> Vec<Window> {
    let mut result = Vec::new();
    unsafe {
        let handle = AXUIElementCreateApplication(pid);
        if handle.is_null() {
            return result;
        }
        let app = Ax(handle);
        AXUIElementSetMessagingTimeout(handle, 0.12);
        let Some(wins) = app.attr("AXWindows") else {
            return result;
        };
        for i in 0..CFArrayGetCount(wins.0).min(100) {
            let w = Ax(CFRetain(CFArrayGetValueAtIndex(wins.0, i)));
            AXUIElementSetMessagingTimeout(w.0, 0.10);
            result.push(Window {
                title: w
                    .attr("AXTitle")
                    .map_or_else(String::new, |s| string(&*s.0.cast::<AnyObject>())),
                minimized: w.flag("AXMinimized"),
                frame: w.frame().unwrap_or_default(),
                id: 0,
                ax: Some(w),
            });
        }
        // AXWindows is not necessarily ordered by recency.
        if result.len() > 1
            && let Some(focused) = app.attr("AXFocusedWindow")
        {
            result.sort_by_key(|w| w.ax.as_ref().is_none_or(|a| CFEqual(a.0, focused.0) == 0));
        }
    }
    result
}

#[derive(Clone, Copy, Default)]
struct Best {
    rank: u8,
    index: Option<usize>,
}
impl Best {
    fn consider(&mut self, rank: u8, index: usize) {
        if rank > self.rank {
            self.rank = rank;
            self.index = Some(index);
        } else if rank == self.rank {
            self.index = None;
        }
    }
}

fn has_suffix(long: &str, short: &str) -> bool {
    !short.is_empty()
        && long.strip_prefix(short).is_some_and(|rest| {
            [" - ", " – ", " — ", " | "].iter().any(|separator| {
                rest.strip_prefix(separator)
                    .is_some_and(|suffix| !suffix.trim().is_empty())
            })
        })
}

const TIGHT_FRAME_TOLERANCE: f64 = 2.;

fn evidence(ax: &Window, surface: &Surface, single: bool, unique_frame: bool) -> Option<u8> {
    if ax.minimized && surface.onscreen {
        return None;
    }
    let cg = &surface.window;
    let (a, b) = (ax.title.trim(), cg.title.trim());
    let named = !a.is_empty() && !b.is_empty();
    let exact = named && a == b;
    let suffix = has_suffix(a, b) || has_suffix(b, a);
    if near(ax.frame, cg.frame, TIGHT_FRAME_TOLERANCE) {
        return match (exact, suffix) {
            (true, _) => Some(7),
            (_, true) => Some(6),
            _ if !named => Some(3),
            // Titles can change between the two reads. Prefer any title match.
            _ if unique_frame && surface.normal && surface.onscreen => Some(1),
            _ => None,
        };
    }
    if !surface.normal || !named {
        return None;
    }
    if near(ax.frame, cg.frame, 12.) && (exact || suffix) {
        return Some(if exact { 5 } else { 4 });
    }
    // A different known frame must never match on just a page title.
    if ax.frame == Default::default() {
        if exact || suffix {
            return Some(2);
        }
        if single && surface.onscreen {
            return Some(1);
        }
    }
    None
}

/// Resolve only mutual, unique best matches within one PID. Reconsider
/// ties after a stronger match has removed a competing window.
fn merge(mut windows: Vec<Window>, surfaces: Vec<Surface>) -> Vec<Window> {
    let single = windows.len() == 1 && surfaces.iter().filter(|s| s.normal).count() == 1;
    // Count before resolving any pairs. Removing a stronger match must
    // never make an originally ambiguous frame look unique.
    let mut ax_counts = vec![0; windows.len()];
    let mut cg_counts = vec![0; surfaces.len()];
    for (i, ax) in windows.iter().enumerate() {
        for (j, surface) in surfaces.iter().enumerate() {
            if near(ax.frame, surface.window.frame, TIGHT_FRAME_TOLERANCE) {
                ax_counts[i] += 1;
                cg_counts[j] += 1;
            }
        }
    }
    let mut pairs = Vec::new();
    for (i, ax) in windows.iter().enumerate() {
        for (j, surface) in surfaces.iter().enumerate() {
            let unique_frame = ax_counts[i] == 1 && cg_counts[j] == 1;
            if let Some(rank) = evidence(ax, surface, single, unique_frame) {
                pairs.push((i, j, rank));
            }
        }
    }
    let mut matched = vec![false; windows.len()];
    let mut used = vec![false; surfaces.len()];
    loop {
        let mut by_ax = vec![Best::default(); windows.len()];
        let mut by_cg = vec![Best::default(); surfaces.len()];
        for &(i, j, rank) in &pairs {
            if !matched[i] && !used[j] {
                by_ax[i].consider(rank, j);
                by_cg[j].consider(rank, i);
            }
        }
        let mut progress = false;
        for (i, best) in by_ax.iter().enumerate() {
            let Some(j) = best.index else { continue };
            if by_cg[j].index != Some(i) {
                continue;
            }
            let cg = &surfaces[j].window;
            let ax = &mut windows[i];
            ax.id = cg.id;
            ax.frame = cg.frame;
            if ax.title.is_empty() {
                ax.title.clone_from(&cg.title);
            }
            matched[i] = true;
            used[j] = true;
            progress = true;
        }
        if !progress {
            break;
        }
    }
    // Don't add duplicate CG-only cards for ambiguous AX candidates.
    for (i, j, _) in pairs {
        if !matched[i] {
            used[j] = true;
        }
    }
    // AX can expose just a subset. The remaining ordinary windows still
    // support previews and application-level activation.
    for (surface, taken) in surfaces.into_iter().zip(used) {
        if !taken && surface.onscreen && surface.normal {
            windows.push(surface.window);
        }
    }
    windows
}

#[cfg(test)]
mod tests {
    use super::*;
    use tenbar::layout::r;

    fn window(id: u32, title: &str, x: f64) -> Window {
        Window {
            ax: None,
            title: title.into(),
            id,
            minimized: false,
            frame: r(x, 20., 880., 680.),
        }
    }

    fn surface(id: u32, title: &str, x: f64) -> Surface {
        Surface {
            window: window(id, title, x),
            onscreen: true,
            normal: true,
        }
    }

    #[test]
    fn loose_matching_requires_nonempty_unambiguous_titles_and_compatible_frames() {
        for (title, other, x) in [
            ("", "", 8.),
            ("", "記事", 8.),
            ("記事", "　", 8.),
            ("記事", "記事の続き", 8.),
            ("記事", "記事", 500.),
        ] {
            let wins = merge(vec![window(0, title, 0.)], vec![surface(5, other, x)]);
            assert_eq!(wins[0].id, 0);
        }
        let mut ax = window(0, "", 0.);
        ax.frame = Default::default();
        assert_eq!(merge(vec![ax], vec![surface(5, "記事", 0.)])[0].id, 0);
        let wins = merge(
            vec![window(0, "記事", 0.)],
            vec![
                surface(5, "記事 — Chrome", 6.),
                surface(6, "記事 — Chrome", 8.),
            ],
        );
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].id, 0);
    }

    #[test]
    fn browser_suffix_and_small_frame_drift_resolve_three_out_of_order_windows() {
        let wins = merge(
            vec![
                window(0, "予定", 15.),
                window(0, "記事 — Google Chrome", 115.),
                window(0, "メール", 215.),
            ],
            vec![
                surface(43, "メール - Google Chrome", 207.),
                surface(41, "予定 – Google Chrome", 21.),
                surface(42, "記事", 124.),
            ],
        );
        assert_eq!(wins.iter().map(|w| w.id).collect::<Vec<_>>(), [41, 42, 43]);
    }

    #[test]
    fn equal_evidence_on_either_side_never_picks_by_enumeration_order() {
        let wins = merge(
            vec![window(0, "同じページ", 20.)],
            vec![
                surface(44, "同じページ", 20.),
                surface(45, "同じページ", 20.),
            ],
        );
        assert_eq!(wins[0].id, 0);
        let wins = merge(
            vec![window(0, "同じページ", 20.), window(0, "同じページ", 20.)],
            vec![surface(44, "同じページ", 20.)],
        );
        assert_eq!((wins[0].id, wins[1].id), (0, 0));
    }

    #[test]
    fn distinct_frames_pair_changing_titles_without_extra_cards() {
        let wins = merge(
            vec![window(0, "進捗 30%", 0.), window(0, "未読 5件", 1000.)],
            vec![surface(42, "未読 6件", 998.), surface(41, "進捗 31%", 2.)],
        );
        assert_eq!(wins.iter().map(|w| w.id).collect::<Vec<_>>(), [41, 42]);
    }

    #[test]
    fn a_title_match_outranks_a_unique_frame_with_a_conflicting_title() {
        let mut named = window(0, "B", 0.);
        named.frame = Default::default();
        let wins = merge(
            vec![window(0, "A", 20.), named],
            vec![surface(41, "B", 20.)],
        );
        assert_eq!((wins[0].id, wins[1].id), (0, 41));
    }

    #[test]
    fn conflicting_titles_require_unique_frames_on_both_sides() {
        let wins = merge(
            vec![window(0, "A", 20.)],
            vec![surface(41, "B", 20.), surface(42, "C", 20.)],
        );
        assert_eq!(wins[0].id, 0);
        let wins = merge(
            vec![window(0, "A", 20.), window(0, "B", 20.)],
            vec![surface(41, "C", 20.)],
        );
        assert_eq!((wins[0].id, wins[1].id), (0, 0));
    }

    #[test]
    fn identical_frames_do_not_pair_conflicting_titles_after_another_match() {
        let wins = merge(
            vec![window(0, "A", 20.), window(0, "B", 20.)],
            vec![surface(41, "A", 20.), surface(42, "C", 20.)],
        );
        assert_eq!(wins[0].id, 41);
        assert_eq!(wins[1].id, 0);
        assert_eq!(wins[2].id, 42);
    }

    #[test]
    fn finder_title_difference_does_not_lose_the_only_window() {
        let ax = window(0, "書類", -740.);
        let wins = merge(vec![ax], vec![surface(71, "Documents — Finder", -739.)]);
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].id, 71);
        assert_eq!(wins[0].title, "書類");
        assert_eq!(wins[0].frame.x, -739.);
    }

    #[test]
    fn missing_ax_frame_only_falls_back_to_a_unique_visible_window() {
        let mut ax = window(0, "書類", -740.);
        ax.frame = Default::default();
        let wins = merge(vec![ax.clone()], vec![surface(71, "Documents", -739.)]);
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].id, 71);
        let wins = merge(vec![ax], vec![surface(71, "", -739.), surface(72, "", 0.)]);
        assert_eq!(wins[0].id, 0);
        assert_eq!(wins[1].id, 71);
        assert_eq!(wins[2].id, 72);
    }

    #[test]
    fn equal_titles_match_by_geometry_and_keep_unlisted_windows() {
        let wins = merge(
            vec![window(0, "A", 100.), window(0, "A", 200.)],
            vec![
                surface(1, "A", 200.),
                surface(2, "", 300.),
                surface(3, "A", 100.),
            ],
        );
        assert_eq!(wins.iter().map(|w| w.id).collect::<Vec<_>>(), [3, 1, 2]);
    }

    #[test]
    fn blank_title_cannot_consume_a_better_match() {
        let wins = merge(
            vec![window(0, "", 100.), window(0, "B", 100.)],
            vec![surface(1, "B", 100.), surface(2, "", 100.)],
        );
        assert_eq!(wins.iter().map(|w| w.id).collect::<Vec<_>>(), [2, 1]);
    }

    #[test]
    fn hidden_and_floating_surfaces_require_matching_ax_windows() {
        let mut minimized = window(0, "A", 100.);
        minimized.minimized = true;
        let mut hidden = surface(1, "A", 100.);
        hidden.onscreen = false;
        let mut floating = surface(2, "B", 200.);
        floating.normal = false;
        let mut unrelated = surface(3, "C", 300.);
        unrelated.onscreen = false;
        let wins = merge(
            vec![minimized, window(0, "B", 200.)],
            vec![surface(4, "A", 100.), floating, hidden, unrelated],
        );
        assert_eq!(wins.iter().map(|w| w.id).collect::<Vec<_>>(), [1, 2, 4]);
        assert!(wins[0].minimized);
    }

    #[test]
    fn no_accessibility_preserves_normal_windows_only() {
        let mut hidden = surface(1, "", 110.);
        hidden.onscreen = false;
        let mut overlay = surface(2, "", 110.);
        overlay.normal = false;
        let wins = merge(vec![], vec![hidden, overlay, surface(3, "", 0.)]);
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].id, 3);
    }
}
