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
use std::{cmp::Reverse, collections::HashMap};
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

/// Match the strongest pairs first, including when the AX and Quartz orders
/// disagree. A missing title is never a wildcard for another window.
fn merge(mut windows: Vec<Window>, surfaces: Vec<Surface>) -> Vec<Window> {
    let mut pairs = Vec::new();
    let single = windows.len() == 1 && surfaces.iter().filter(|s| s.normal).count() == 1;
    for (i, ax) in windows.iter().enumerate() {
        for (j, surface) in surfaces.iter().enumerate() {
            if ax.minimized && surface.onscreen {
                continue;
            }
            let cg = &surface.window;
            let bounds = near(ax.frame, cg.frame, 2.);
            let title = !ax.title.is_empty() && cg.title == ax.title;
            // Some clients omit both AXPosition and AXSize. If there's
            // exactly one ordinary visible window, there's still a unique
            // target. A different *known* frame must not take this path.
            let only = single && surface.onscreen && ax.frame == Default::default();
            if !(bounds || surface.normal && (title || only)) {
                continue;
            }
            let rank = (bounds, title, surface.normal, surface.onscreen);
            pairs.push((Reverse(rank), i, j));
        }
    }
    pairs.sort_unstable();
    let mut matched = vec![false; windows.len()];
    let mut used = vec![false; surfaces.len()];
    for (_, i, j) in pairs {
        if matched[i] || used[j] {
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
