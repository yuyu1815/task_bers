//! Network flyout. Hits carry row indexes, never the network names.
use super::{Bar, Hit, Network};
use crate::{
    mac,
    menu::{NET_URL, WIFI_URL},
    paint::{Scene, Theme},
    status::wifi::{self, Access, Entry, Request, Security, Snapshot, State},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use tenbar::layout::{Rect, r};

const LOCATION_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices";
const COMPACT: f64 = 248.;
fn footer(h: f64) -> f64 {
    if h < COMPACT { 60. } else { 110. }
}
const ROW: f64 = 46.;
const EXPAND: f64 = 46.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Select(usize),
    Disconnect(usize),
    Power(bool),
    Location,
    Join,
    Settings,
    Network,
    Refresh,
    Page(i32),
}

#[derive(Default)]
pub struct Panel {
    list: Snapshot,
    pending: Option<(mpsc::Receiver<Snapshot>, Instant)>,
    check: Option<Instant>,
    route: Option<Network>,
    permission: Option<Access>,
    selected: Option<usize>,
    first: usize,
}

impl Panel {
    fn size(&self) -> (f64, f64) {
        // An adapter or permission message doesn't need a full list's worth
        // of empty space. Keep the controls at the taskbar edge.
        let compact = self.list.entries.is_empty()
            && (self.pending.is_none()
                || matches!(self.permission, Some(Access::Ask | Access::Blocked)));
        (360., if compact { 252. } else { 504. })
    }

    fn start(&mut self, request: Request, route: Network) {
        let access = wifi::access();
        let now = Instant::now();
        *self = Self {
            pending: Some((wifi::submit(request, access), now)),
            check: Some(now),
            route: Some(route),
            permission: Some(access),
            ..Self::default()
        };
    }
    fn replace(&mut self, list: Snapshot) {
        self.first = 0;
        self.selected = list.entries.iter().position(|e| e.current);
        self.list = list;
    }

    fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Some((reply, started)) = &self.pending {
            let list = match reply.try_recv() {
                Err(mpsc::TryRecvError::Empty) if started.elapsed() < Duration::from_secs(20) => {
                    break;
                }
                Err(_) => Snapshot {
                    error: Some("Wi-Fi の状態を取得できませんでした"),
                    ..Snapshot::default()
                },
                Ok(list) => list,
            };
            if !matches!(list.state, State::Checking | State::Scanning) || list.error.is_some() {
                self.pending = None;
            }
            self.replace(list);
            changed = true;
        }
        changed
    }

    fn header(&self, route: Network) -> bool {
        if route == Network::Wifi && matches!(self.list.state, State::Off | State::NoAdapter) {
            return false;
        }
        route == Network::Wired
            || (route != Network::Unknown && !self.list.entries.iter().any(|e| e.current))
    }
    fn notice(&self) -> Option<&'static str> {
        self.list.error.or(match self.list.state {
            State::Checking => Some("Wi-Fi の状態を確認中…"),
            State::Scanning => Some("周囲の Wi-Fi を検索中…"),
            State::Failed => Some("Wi-Fi 一覧を取得できませんでした"),
            State::NoAdapter => Some("Wi-Fi アダプタを確認できません"),
            State::Off => Some("Wi-Fi はオフです"),
            State::Permission => Some("Wi-Fi 名の表示には位置情報の許可が必要です"),
            State::Restricted => Some("位置情報サービスで TenBar を許可してください"),
            State::Unnamed => Some("周囲の Wi-Fi 名を取得できませんでした"),
            State::Ready if self.list.entries.is_empty() => Some("周囲に Wi-Fi が見つかりません"),
            State::Ready => None,
        })
    }
    fn top(&self, route: Network, h: f64) -> f64 {
        8. + if h >= COMPACT && self.header(route) {
            38.
        } else {
            0.
        } + if self.notice().is_some() { 36. } else { 0. }
    }
    fn rows(&self, route: Network, height: f64) -> usize {
        ((height - footer(height) - self.top(route, height) - EXPAND) / ROW)
            .floor()
            .max(1.) as usize
    }
    fn select(&mut self, index: usize, rows: usize) {
        if index < self.list.entries.len() {
            self.selected = Some(index);
            self.first = self.first.min(index).max((index + 1).saturating_sub(rows));
        }
    }
    fn next_row(&self, down: bool, rows: usize) -> usize {
        let end = (self.first + rows).min(self.list.entries.len());
        match self.selected.filter(|i| (self.first..end).contains(i)) {
            Some(i) if down => (i + 1).min(self.list.entries.len().saturating_sub(1)),
            Some(i) => i.saturating_sub(1),
            None if down => self.first,
            None => end.saturating_sub(1),
        }
    }
    fn scroll(&mut self, step: i32, rows: usize) {
        self.first = self
            .first
            .saturating_add_signed(step as isize)
            .min(self.list.entries.len().saturating_sub(rows));
    }
    fn sample() -> Self {
        let entries = [
            ("Studio-5G", -46, Security::Protected),
            ("Studio-2G", -53, Security::Protected),
            ("Library", -63, Security::Protected),
            ("Cafe Terrace", -69, Security::Open),
            ("Guest Wi-Fi", -74, Security::Protected),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (name, signal, security))| Entry {
            name: name.into(),
            signal,
            security,
            current: index == 0,
        })
        .collect();
        Self {
            list: Snapshot {
                state: State::Ready,
                entries,
                error: None,
            },
            selected: Some(0),
            ..Self::default()
        }
    }
}

impl Bar {
    pub(crate) fn prepare_wifi(&mut self) -> (f64, f64) {
        if self.demo {
            self.wifi = Panel::sample();
        } else {
            self.wifi.start(Request::List, self.network);
        }
        self.wifi.size()
    }
    pub(crate) fn poll_wifi(&mut self) {
        if self.demo {
            return;
        }
        let mut changed = false;
        if self
            .wifi
            .check
            .is_some_and(|time| time.elapsed() >= Duration::from_secs(1))
        {
            self.wifi.check = Some(Instant::now());
            if self.wifi.permission != Some(wifi::access())
                || (self.wifi.pending.is_none() && self.wifi.route != Some(self.network))
            {
                self.wifi.start(Request::List, self.network);
                changed = true;
            }
        }
        if self.wifi.receive() || changed {
            // A pointer-down on a stale row must never dispatch on new data.
            self.popup_down = None;
            self.panel_focus = None;
            self.hot = None;
            let (w, h) = self.wifi.size();
            self.position(w, h);
            self.draw_popup();
        }
    }

    pub(crate) fn wifi_action(&mut self, action: Action) {
        match action {
            Action::Select(i) => {
                self.wifi
                    .select(i, self.wifi.rows(self.network, self.pop.frame.h));
                self.draw_popup();
                return;
            }
            Action::Page(step) => {
                self.wifi_scroll(step * self.wifi.rows(self.network, self.pop.frame.h) as i32);
                return;
            }
            _ if self.demo => return,
            Action::Location if self.wifi.list.state == State::Permission => {
                if wifi::request_access() {
                    self.dismiss();
                } else {
                    self.wifi.list.error = Some("TenBar.app から位置情報の許可を申請してください");
                    self.draw_popup();
                }
                return;
            }
            Action::Location | Action::Settings | Action::Join | Action::Network => {
                let url = match action {
                    Action::Location => LOCATION_URL,
                    Action::Network => NET_URL,
                    _ => WIFI_URL,
                };
                self.dismiss();
                if !mac::open_url(url) {
                    self.message("システム設定を開けませんでした");
                }
                return;
            }
            _ if self.wifi.pending.is_some() => return,
            _ => {}
        }
        let request = match action {
            Action::Disconnect(i) if self.wifi.selected == Some(i) => {
                let Some(entry) = self.wifi.list.entries.get(i).filter(|e| e.current) else {
                    return;
                };
                Request::Disconnect(entry.name.clone())
            }
            Action::Power(on) if self.wifi.list.power() == Some(!on) => {
                if !on
                    && !mac::confirm(
                        "Wi-Fi をオフにしますか？",
                        "この Mac の Wi-Fi 接続が切れます。",
                        "オフにする",
                    )
                {
                    return;
                }
                Request::Power(on)
            }
            Action::Refresh => Request::List,
            _ => return,
        };
        self.wifi.start(request, self.network);
        self.panel_focus = None;
        self.hot = None;
        self.draw_popup();
    }
    pub(crate) fn wifi_key(&mut self, code: u16) {
        let n = self.wifi.list.entries.len();
        match code {
            116 | 121 => self.wifi_action(Action::Page(if code == 116 { -1 } else { 1 })),
            125 | 126 if n > 0 => {
                let rows = self.wifi.rows(self.network, self.pop.frame.h);
                let i = self.wifi.next_row(code == 125, rows);
                self.hot = None;
                self.panel_focus = Some(Hit::Wifi(Action::Select(i)));
                self.wifi_action(Action::Select(i));
            }
            36 | 49 | 76 if matches!(self.panel_focus, Some(Hit::Wifi(Action::Select(i))) if self.wifi.selected == Some(i)) => {
                self.quick_key(48)
            }
            _ => self.quick_key(code),
        }
    }
    pub(crate) fn wifi_scroll(&mut self, step: i32) {
        self.wifi
            .scroll(step, self.wifi.rows(self.network, self.pop.frame.h));
        self.panel_focus = None;
        self.hot = None;
        self.draw_popup();
    }

    pub(crate) fn wifi_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        s.background(r(0., 0., w, h), t.bg, 0.94);
        let mut y = 8.;
        if h >= COMPACT && self.wifi.header(self.network) {
            s.glyph(self.network.glyph(), r(16., y + 8., 20., 20.), t.fg);
            let title = if self.network == Network::Wifi && self.wifi.list.state == State::Ready {
                "Wi-Fi 接続（接続名を取得できません）"
            } else {
                self.network.description()
            };
            s.heading(r(48., y, w - 60., 36.), title, t.fg, 14.);
            y += 38.;
        }
        if let Some(text) = self.wifi.notice() {
            let b = r(16., y, w - 32., 36.);
            s.text(b, text, t.hint, 12.5);
            if self.wifi.list.entries.is_empty()
                && matches!(
                    self.wifi.list.state,
                    State::Permission | State::Restricted | State::Unnamed
                )
            {
                let button = b.at(-4., 38., 182., 34.);
                if self.hit(Hit::Wifi(Action::Location), button) {
                    s.fill(button, t.hover);
                }
                let title = if self.wifi.list.state == State::Permission {
                    "位置情報の許可を申請"
                } else {
                    "位置情報サービスを開く"
                };
                s.text(button.inset(4.), title, t.accent, 13.);
                s.glyph("open", button.at(158., 10., 14., 14.), t.accent);
            }
            y += 36.;
        }
        let bottom = h - footer(h);
        let rows = self.wifi.rows(self.network, h);
        let count = self.wifi.list.entries.len();
        self.wifi.scroll(0, rows);
        let first = self.wifi.first;
        let end = (first + rows).min(count);
        for index in first..end {
            // Never leave a clipped Disconnect target above the footer on
            // a short display with an unusually tall multi-row taskbar.
            if y + ROW > bottom {
                break;
            }
            let expanded = self.wifi.selected == Some(index) && y + ROW + EXPAND <= bottom;
            let height = ROW + if expanded { EXPAND } else { 0. };
            let b = r(6., y, w - 12., height);
            self.wifi_row(s, t, b, index, expanded);
            y += height;
        }
        if count > rows && bottom > self.wifi.top(self.network, h) {
            let top = self.wifi.top(self.network, h);
            let unit = (bottom - top) / count as f64;
            s.pill(
                r(w - 4., top + first as f64 * unit, 3., rows as f64 * unit),
                t.hint,
            );
            for (x, step, glyph, enabled) in [
                (
                    if h < COMPACT { 3. } else { w - 82. },
                    -1,
                    "tray",
                    first > 0,
                ),
                (
                    if h < COMPACT { w - 35. } else { w - 48. },
                    1,
                    "down",
                    end < count,
                ),
            ] {
                let b = r(x, bottom + 4., 32., if h < COMPACT { 49. } else { 30. });
                if enabled && self.hit(Hit::Wifi(Action::Page(step)), b) {
                    s.fill(b, t.hover);
                }
                s.glyph(
                    glyph,
                    b.center(14., 14.),
                    if enabled { t.fg } else { t.line },
                );
            }
        }
        self.wifi_footer(s, t, w, h);
    }

    fn wifi_row(&mut self, s: &mut Scene, t: &Theme, b: Rect, i: usize, expanded: bool) {
        let entry = self.wifi.list.entries[i].clone();
        let hover = self.hit(Hit::Wifi(Action::Select(i)), b);
        let bg = if hover {
            t.hover
        } else if expanded {
            if self.config.light {
                0xe6e6e6
            } else {
                0x292929
            }
        } else {
            t.bg
        };
        if hover || expanded {
            s.fill(b, bg);
        }
        if expanded {
            let accent = if self.config.light {
                t.accent
            } else {
                0x4dc3fa
            };
            s.pill(b.at(0., 13., 3., b.h - 26.), accent);
        }
        let signal = b.at(11., if expanded { 7. } else { 11. }, 22., 22.);
        s.wifi_signal(signal, entry.bars(), t.fg, t.active);
        if entry.security == Security::Protected {
            let lock = signal.at(14., 12., 10., 11.);
            s.fill(lock.inset(-1.), bg);
            s.glyph("lock", lock, t.fg);
        }
        let label = entry.label();
        if expanded {
            s.text(b.at(44., 5., b.w - 52., 22.), label, t.fg, 14.);
            let protection = match entry.security {
                Security::Protected => "セキュリティ保護あり",
                Security::Open => "セキュリティ保護なし",
                Security::Unknown => "セキュリティ不明",
            };
            let status = if entry.current {
                format!("接続済み、{protection}")
            } else {
                protection.into()
            };
            s.text(b.at(44., 26., b.w - 52., 20.), status, t.hint, 12.5);
            if self.wifi.pending.is_none() {
                let button = b.at(b.w - 138., b.h - 38., 126., 30.);
                let (action, title) = if entry.current {
                    (Action::Disconnect(i), "切断")
                } else {
                    s.text(
                        b.at(44., b.h - 38., b.w - 188., 30.),
                        "設定で同じ名前を選択",
                        t.hint,
                        11.5,
                    );
                    (Action::Join, "Wi-Fi 設定を開く")
                };
                let hot = self.hit(Hit::Wifi(action), button);
                s.fill(button, if hot { t.active } else { t.hover });
                s.border(button, if hot { t.fg } else { t.line }, 1.);
                s.center(button, title, t.fg, 13.);
            }
        } else {
            let right = if entry.current { 84. } else { 8. };
            s.text(b.at(44., 0., b.w - 44. - right, b.h), label, t.fg, 14.);
            if entry.current {
                s.text(b.at(b.w - 72., 0., 68., b.h), "接続済み", t.accent, 12.);
            }
        }
    }

    fn wifi_footer(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        if h < COMPACT {
            // Preserve a full expanded network row on a 160 pt panel. The
            // previous/next buttons use the margins of this same toolbar.
            let power = self.wifi.list.power();
            let busy = self.wifi.pending.is_some();
            let width = (w - 74.) / 4.;
            for (i, (action, icon, title)) in [
                (
                    power.map(|v| Action::Power(!v)),
                    "wifi",
                    if power == Some(false) {
                        "オフ"
                    } else {
                        "Wi-Fi"
                    },
                ),
                (Some(Action::Refresh), "wifi-refresh", "更新"),
                (Some(Action::Settings), "settings", "設定"),
                (Some(Action::Network), self.network.glyph(), "通信"),
            ]
            .into_iter()
            .enumerate()
            {
                let area = r(37. + i as f64 * width, h - 56., width - 3., 49.);
                let hot = action.is_some_and(|a| (!busy || i > 1) && self.hit(Hit::Wifi(a), area));
                let active = i == 0 && power == Some(true);
                let ink = if active {
                    0x101010
                } else if busy && i < 2 || action.is_none() {
                    t.hint
                } else {
                    t.fg
                };
                s.fill(area, if active { 0x4dc3fa } else { t.hover });
                if hot {
                    s.border(area, t.fg, 1.);
                }
                s.glyph(icon, area.at(0., 0., area.w, 25.).center(15., 15.), ink);
                s.center(area.at(0., 25., area.w, 21.), title, ink, 11.);
            }
            return;
        }
        let link = r(12., h - footer(h) + 2., w - 100., 34.);
        if self.hit(Hit::Wifi(Action::Network), link) {
            s.fill(link, t.hover);
        }
        s.text(
            link.inset(4.),
            "ネットワークとインターネットの設定",
            if self.config.light {
                t.accent
            } else {
                0x82dcff
            },
            13.,
        );
        let power = self.wifi.list.power();
        let busy = self.wifi.pending.is_some();
        let name = self
            .wifi
            .list
            .entries
            .iter()
            .find(|e| e.current)
            .map(Entry::label);
        let wifi = match power {
            Some(true) => name.as_deref().unwrap_or("Wi-Fi オン"),
            Some(false) => "Wi-Fi オフ",
            None => "Wi-Fi",
        };
        let width = ((w - 40.) / 3.).floor();
        for (i, (action, glyph, label)) in [
            (power.map(|on| Action::Power(!on)), "wifi", wifi),
            (
                Some(Action::Refresh),
                "wifi-refresh",
                if busy { "更新中…" } else { "更新" },
            ),
            (Some(Action::Settings), "settings", "Wi-Fi 設定"),
        ]
        .into_iter()
        .enumerate()
        {
            let b = r(16. + i as f64 * (width + 4.), h - 70., width, 56.);
            let enabled = action.is_some() && (!busy || i == 2);
            let selected = i == 0 && power == Some(true);
            let bg = if selected {
                0x4dc3fa
            } else if self.config.light {
                0xe6e6e6
            } else {
                0x2b2b2b
            };
            let fg = if selected {
                0x101010
            } else if enabled {
                t.fg
            } else {
                t.hint
            };
            s.fill(b, bg);
            if enabled
                && let Some(action) = action
                && self.hit(Hit::Wifi(action), b)
            {
                s.border(b, t.fg, 1.);
            }
            s.glyph(glyph, b.at(9., 7., 16., 16.), fg);
            s.text(b.at(8., 30., b.w - 12., 21.), label, fg, 12.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_list_previews_then_completes_or_times_out_without_reusing_names() {
        let mut panel = Panel::default();
        let (send, receive) = mpsc::channel();
        panel.pending = Some((receive, Instant::now()));
        assert!(!panel.receive());
        let mut preview = Panel::sample().list;
        preview.state = State::Scanning;
        preview.entries.truncate(1);
        assert!(send.send(preview).is_ok());
        assert!(panel.receive());
        assert!(panel.pending.is_some());
        assert_eq!(panel.list.entries.len(), 1);
        assert!(send.send(Panel::sample().list).is_ok());
        assert!(panel.receive());
        assert!(panel.pending.is_none());
        assert_eq!(panel.list.entries.len(), 5);
        assert!(send.send(Snapshot::default()).is_err());

        let (late, receive) = mpsc::channel();
        panel.pending = Some((receive, Instant::now() - Duration::from_secs(21)));
        assert!(panel.receive());
        assert!(panel.list.error.is_some());
        assert!(panel.list.entries.is_empty());
        assert!(late.send(Panel::sample().list).is_err());
    }

    #[test]
    fn selection_follows_the_viewport_and_replacement_clears_stale_actions() {
        let mut panel = Panel::sample();
        assert!(!panel.header(Network::Wifi));
        assert!(panel.header(Network::Wired));
        assert_eq!(panel.size(), (360., 504.));
        let rows = panel.rows(Network::Wired, 314.);
        assert_eq!(rows, 2);
        panel.select(4, rows);
        assert_eq!((panel.first, panel.selected), (3, Some(4)));
        panel.scroll(9, rows);
        assert_eq!(panel.first, 3);
        panel.scroll(-9, rows);
        assert_eq!(panel.first, 0);
        assert_eq!(panel.next_row(true, rows), 0);
        assert_eq!(panel.next_row(false, rows), 1);
        panel.select(1, rows);
        panel.select(99, rows);
        assert_eq!(panel.selected, Some(1));
        panel.replace(Snapshot {
            state: State::Restricted,
            ..Default::default()
        });
        assert_eq!((panel.first, panel.selected), (0, None));
        assert!(panel.header(Network::Wifi));
        assert!(panel.notice().unwrap().contains("位置情報"));
        assert!(panel.list.entries.is_empty());
        assert_eq!(panel.size(), (360., 252.));
    }

    #[test]
    fn loading_missing_hardware_power_and_privacy_are_distinct() {
        let mut panel = Panel::default();
        for (state, power, text) in [
            (State::Checking, None, "確認中"),
            (State::NoAdapter, None, "アダプタ"),
            (State::Off, Some(false), "オフ"),
            (State::Permission, Some(true), "許可"),
            (State::Unnamed, Some(true), "Wi-Fi 名"),
            (State::Failed, Some(true), "一覧"),
            (State::Ready, Some(true), "見つかりません"),
        ] {
            panel.replace(Snapshot {
                state,
                ..Default::default()
            });
            assert_eq!(panel.list.power(), power);
            assert!(panel.notice().unwrap().contains(text));
        }
    }
}
