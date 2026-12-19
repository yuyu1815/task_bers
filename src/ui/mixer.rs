//! The blue strip controls the current output. The rows below control
//! individual playback clients. All hits carry a source identity, so a
//! disappearing app cannot redirect a drag to the next row.
use super::{Bar, Fly, Hit, Pointer, Rect, r};
use crate::{
    paint::{BLUE, Scene, Theme, WHITE},
    sound::{Level, Source, State},
};

const HEAD: f64 = 86.;
const ROW: f64 = 50.;
const FOOT: f64 = 38.;
const PAGE: f64 = 30.;
const PRIVACY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Enable(Source),
    Slider(Source),
    Mute(Source),
    Page(bool),
    Reset,
}

#[derive(Default, PartialEq)]
pub struct Panel {
    rows: Vec<(Source, State)>,
    problem: Option<&'static str>,
    offset: usize,
    slots: usize,
}

impl Panel {
    fn measure(&mut self, available: f64) -> (f64, f64) {
        let count = self.rows.len().clamp(1, 8);
        let height = available - HEAD - FOOT;
        let paged = count < self.rows.len() || count as f64 * ROW > height;
        self.slots = if paged {
            (((height - PAGE) / ROW) as usize).clamp(1, count)
        } else {
            count
        };
        self.offset = self.offset.min(self.rows.len().saturating_sub(self.slots));
        let pages = if self.slots < self.rows.len() {
            PAGE
        } else {
            0.
        };
        (360., HEAD + FOOT + ROW * self.slots as f64 + pages)
    }

    pub(super) fn level(&self, source: &Source) -> Option<Level> {
        match self.rows.iter().find(|(s, _)| s == source)?.1 {
            State::Ready(level) => Some(level),
            _ => None,
        }
    }

    fn page(&mut self, forward: bool) {
        let last = self.rows.len().saturating_sub(self.slots);
        self.offset = if forward {
            (self.offset + self.slots).min(last)
        } else {
            self.offset.saturating_sub(self.slots)
        };
    }
}

fn percentage(track: Rect, x: f64) -> u8 {
    // The hit area includes the whole thumb, even at 0 and 100.
    (((x - track.x - 4.) / (track.w - 8.)).clamp(0., 1.) * 100.).round() as u8
}

fn slider(s: &mut Scene, t: &Theme, area: Rect, level: Level, hot: bool, master: bool) {
    let rail = area.center(area.w, 2.);
    let pos = (area.w * level.value as f64 / 100.).round();
    let blue = if t.fg == WHITE { 0x008fe6 } else { BLUE };
    let accent = if level.muted { t.hint } else { blue };
    s.fill(rail, if t.fg == WHITE { 0x53616c } else { 0x9babb6 });
    s.fill(rail.at(0., 0., pos, 2.), accent);
    let knob = if master { 24. } else { 19. };
    s.pill(
        area.at(pos - 4., ((area.h - knob) / 2.).floor(), 8., knob),
        if hot { t.fg } else { accent },
    );
}

impl Bar {
    fn mixer_size(&mut self) -> (f64, f64) {
        let bar = if self.config.edge.vertical() {
            0.
        } else {
            self.bar.frame.h
        };
        self.mixer.measure(self.screen.h - bar)
    }

    fn mixer_snapshot(&mut self) -> Panel {
        let mut panel = Panel {
            offset: self.mixer.offset,
            ..Default::default()
        };
        if self.demo {
            #[cfg(debug_assertions)]
            for (path, name, value, muted) in [
                ("/System/Applications/Music.app", "ミュージック", 78, false),
                ("/Applications/Safari.app", "Safari", 42, false),
                (
                    "/System/Applications/Podcasts.app",
                    "ポッドキャスト",
                    60,
                    true,
                ),
                (
                    "/System/Applications/QuickTime Player.app",
                    "QuickTime Player",
                    92,
                    false,
                ),
            ] {
                panel.rows.push((
                    Source::example(path, name),
                    State::Ready(Level { value, muted }),
                ));
            }
        } else {
            match self.mix.snapshot() {
                Ok(rows) => panel.rows = rows,
                Err(reason) => panel.problem = Some(reason),
            }
        }
        panel
    }

    pub(crate) fn prepare_mixer(&mut self) -> (f64, f64) {
        self.mixer = self.mixer_snapshot();
        self.mixer_size()
    }

    pub(crate) fn poll_mixer(&mut self) {
        if self.demo {
            return;
        }
        self.mix.poll(self.fly == Fly::Sound);
        if self.fly != Fly::Sound {
            return;
        }
        let mut next = self.mixer_snapshot();
        next.slots = self.mixer.slots;
        if self.mixer != next {
            if self
                .mixer
                .rows
                .iter()
                .map(|r| &r.0)
                .ne(next.rows.iter().map(|r| &r.0))
            {
                self.popup_down = None;
                self.panel_focus = None;
                self.hot = None;
            }
            self.mixer = next;
            let (w, h) = self.mixer_size();
            self.position(w, h);
            self.draw_popup();
        }
    }

    fn change_level(&mut self, source: &Source, level: Level) {
        let Some((_, state @ State::Ready(_))) =
            self.mixer.rows.iter_mut().find(|(s, _)| s == source)
        else {
            return;
        };
        *state = if self.demo {
            State::Ready(level)
        } else {
            self.mix.set(source, level)
        };
        if !matches!(state, State::Ready(_)) {
            self.panel_focus = None;
            self.popup_down = None;
        }
        self.draw_popup();
    }

    pub(crate) fn mixer_action(&mut self, action: Action) {
        if self.fly != Fly::Sound {
            return;
        }
        match action {
            Action::Enable(source) => {
                if !self.mixer.rows.iter().any(|(s, state)| {
                    s == &source && matches!(state, State::Off | State::Failed(_))
                }) {
                    return;
                }
                self.panel_focus = None;
                if self.demo {
                    if let Some((_, state)) = self.mixer.rows.iter_mut().find(|(s, _)| s == &source)
                    {
                        *state = State::Ready(Level::new(100));
                    }
                    self.draw_popup();
                } else {
                    self.mix.enable(&source);
                    self.poll_mixer();
                }
            }
            Action::Mute(source) | Action::Slider(source) => {
                if let Some(level) = self.mixer.level(&source) {
                    self.change_level(&source, level.toggled());
                }
            }
            Action::Reset => {
                self.mix = Default::default();
                self.panel_focus = None;
                if self.demo {
                    for (_, state) in &mut self.mixer.rows {
                        *state = State::Off;
                    }
                    self.draw_popup();
                } else {
                    self.poll_mixer();
                }
            }
            Action::Page(forward) => {
                self.mixer.page(forward);
                self.hot = None;
                self.panel_focus = None;
                self.popup_down = None;
                self.draw_popup();
            }
        }
    }

    pub(crate) fn mixer_key(&mut self, code: u16) -> bool {
        if let Some(Hit::Mixer(Action::Slider(source))) = self.panel_focus.clone()
            && let Some(level) = self.mixer.level(&source)
            && matches!(code, 123..=126)
        {
            let delta = if matches!(code, 124 | 126) { 2 } else { -2 };
            self.change_level(
                &source,
                Level::new(level.value.saturating_add_signed(delta)),
            );
            return true;
        }
        if matches!(code, 116 | 121) && self.mixer.rows.len() > self.mixer.slots {
            self.mixer_action(Action::Page(code == 121));
            return true;
        }
        false
    }

    pub(crate) fn mixer_mouse(&mut self, x: f64, y: f64, kind: Pointer) -> bool {
        if let Pointer::Wheel(d) = kind {
            if !d.is_finite() || d == 0. {
                return true;
            }
            if y >= HEAD && self.mixer.rows.len() > self.mixer.slots {
                self.mixer_action(Action::Page(d < 0.));
                return true;
            }
            match self.hit_at(x, y) {
                Some(Hit::Volume) => {
                    if let Some((v, _)) = self.sound {
                        self.set_volume(Some(v + d.signum() as f32 * 0.02));
                    }
                }
                Some(Hit::Mixer(Action::Slider(source))) => {
                    if let Some(level) = self.mixer.level(&source) {
                        let delta = if d > 0. { 2 } else { -2 };
                        self.change_level(
                            &source,
                            Level::new(level.value.saturating_add_signed(delta)),
                        );
                    }
                }
                _ => {}
            }
            return true;
        }
        let hit = match kind {
            Pointer::Down => self.hit_at(x, y),
            Pointer::Drag | Pointer::Up => self.popup_down.clone(),
            _ => return false,
        };
        let Some(Hit::Mixer(Action::Slider(ref source))) = hit else {
            return false;
        };
        if matches!(kind, Pointer::Down) {
            self.panel_focus = None;
            self.popup_down = hit.clone();
        } else if matches!(kind, Pointer::Up) {
            self.popup_down = None;
        }
        if let Some((_, track)) = self.hits.iter().find(|(h, _)| Some(h) == hit.as_ref()) {
            self.change_level(source, Level::new(percentage(*track, x)));
        }
        true
    }

    pub(crate) fn sound_scene(&mut self, s: &mut Scene, t: &Theme, w: f64) {
        let h = self.pop.frame.h;
        let light = self.config.light;
        s.background(
            r(0., 0., w, h),
            if light { 0xfafafa } else { 0x090a0c },
            0.96,
        );
        let paged = self.mixer.slots < self.mixer.rows.len();
        let compact = h < HEAD + ROW + FOOT + if paged { PAGE } else { 0. };
        let (header, title, foot, page) = if compact {
            (64., 30., 30., 20.)
        } else {
            (HEAD, 38., FOOT, PAGE)
        };
        s.fill(
            r(0., 0., w, header),
            if light { 0xdceffc } else { 0x00243e },
        );
        let head = r(4., 2., w - 8., title - 2.);
        if self.hit(Hit::Outputs, head) {
            s.fill(head, t.hover);
        }
        let label = self
            .current_output
            .as_ref()
            .map_or("再生デバイスを選択", |(_, name)| name.as_str());
        s.text(head.at(10., 0., w - 54., head.h), label, t.fg, 15.);
        s.glyph(
            "tray",
            head.at(w - 40., (head.h - 16.) / 2., 16., 16.),
            t.fg,
        );
        let bar = r(0., title, w, header - title - 4.);
        if let Some((value, muted)) = self.sound {
            let icon = bar.at(6., 0., 46., bar.h);
            if self.can_mute && self.hit(Hit::Mute, icon) {
                s.fill(icon, t.hover);
            }
            s.glyph(
                self.sound_glyph(),
                icon.center(23., 23.),
                if self.can_mute { t.fg } else { t.hint },
            );
            let track = bar.at(61., 0., w - 120., bar.h);
            let hot = self.hit(Hit::Volume, track);
            let value = (value * 100.).round() as u8;
            slider(s, t, track, Level { value, muted }, hot, true);
            s.center(
                bar.at(w - 53., 0., 48., bar.h),
                value.to_string(),
                t.fg,
                23.,
            );
        } else {
            s.text(
                bar.at(14., 0., w - 28., bar.h),
                if self.current_output.is_some() {
                    "音量は出力機器で調節してください"
                } else {
                    "音声出力が見つかりません"
                },
                t.hint,
                13.,
            );
        }
        let n = self.mixer.rows.len();
        if n == 0 {
            s.heading(
                r(14., header + 5., w - 28., 30.),
                "アプリ別の音量",
                t.fg,
                13.,
            );
            s.text(
                r(
                    14.,
                    header + 34.,
                    w - 28.,
                    (h - header - 34.).clamp(20., 36.),
                ),
                self.mixer.problem.unwrap_or("再生中のアプリはありません"),
                t.hint,
                12.,
            );
            return;
        }
        let footer = (h - foot).max(header);
        let page_y = if paged { footer - page } else { footer };
        let row = (page_y - header) / self.mixer.slots as f64;
        for i in 0..self.mixer.slots {
            let (source, state) = self.mixer.rows[self.mixer.offset + i].clone();
            let area = r(0., header + i as f64 * row, w, row);
            self.playback_row(s, t, area, source, state);
        }
        if paged {
            let start = self.mixer.offset;
            let end = start + self.mixer.slots;
            s.center(
                r(50., page_y, w - 100., page),
                format!("{} – {end}  /  {n}", start + 1),
                t.hint,
                11.,
            );
            for (forward, x, glyph, enabled) in [
                (false, 4., "tray", start > 0),
                (true, w - 48., "down", end < n),
            ] {
                let b = r(x, page_y, 44., page);
                if enabled && self.hit(Hit::Mixer(Action::Page(forward)), b) {
                    s.fill(b, t.hover);
                }
                s.glyph(
                    glyph,
                    b.center(15., 15.),
                    if enabled { t.fg } else { t.line },
                );
            }
        }
        s.fill(r(0., footer, w, 1.), t.line);
        let has = |test: fn(State) -> bool| self.mixer.rows.iter().any(|(_, state)| test(*state));
        let busy = has(|v| v == State::Checking);
        let failed = has(|v| matches!(v, State::Failed(_)));
        let ready = has(|v| matches!(v, State::Ready(_)));
        let active = has(|v| matches!(v, State::Ready(level) if level.muted || level.value < 100));
        let reset = busy || ready;
        let info = r(
            7.,
            footer + 3.,
            w - if reset { 135. } else { 14. },
            foot - 6.,
        );
        let status = if failed {
            if self.hit(Hit::Url(PRIVACY), info) {
                s.fill(info, t.hover);
            }
            "システム音声の収録設定を開く"
        } else if busy {
            "収録許可と音声を確認中…"
        } else if active {
            "調節中 ・ 無音 3 秒で解除"
        } else if ready {
            "再生音を確認しました"
        } else if has(|v| v == State::Off) {
            "「調節する」でシステム音声の収録を許可"
        } else {
            "このアプリでは個別調節できません"
        };
        s.text(
            info.at(6., 0., info.w - 8., info.h),
            status,
            if failed { t.accent } else { t.hint },
            11.5,
        );
        if reset {
            let b = r(w - 124., footer + 3., 117., foot - 6.);
            if self.hit(Hit::Mixer(Action::Reset), b) {
                s.fill(b, t.hover);
            }
            s.center(b, "すべて元に戻す", t.accent, 12.);
        }
    }

    fn playback_row(&mut self, s: &mut Scene, t: &Theme, area: Rect, source: Source, state: State) {
        let icon = area.at(6., 2., 46., area.h - 4.);
        if matches!(state, State::Ready(_))
            && self.hit(Hit::Mixer(Action::Mute(source.clone())), icon)
        {
            s.fill(icon, t.hover);
        }
        if source.path.is_empty() {
            s.glyph("sound", icon.center(22., 22.), t.hint);
        } else {
            s.image(icon.center(32., 32.), self.icon(&source.path));
        }
        let label = self
            .running
            .iter()
            .find(|a| a.path == source.path)
            .map_or(&source.name, |a| &a.name)
            .clone();
        let w = area.w;
        match state {
            State::Ready(level) => {
                if level.muted {
                    let badge = icon.at(24., icon.h - 17., 17., 17.);
                    s.dot(badge, 0xba2630);
                    s.glyph("close", badge.center(11., 11.), WHITE);
                }
                s.text(area.at(60., 2., w - 118., 18.), label, t.hint, 11.5);
                let track = area.at(57., 20., w - 112., area.h - 22.);
                let hot = self.hit(Hit::Mixer(Action::Slider(source)), track);
                slider(
                    s,
                    t,
                    track.at(4., 0., track.w - 8., track.h),
                    level,
                    hot,
                    false,
                );
                s.center(
                    area.at(w - 53., 0., 48., area.h),
                    level.value.to_string(),
                    t.fg,
                    17.,
                );
            }
            State::Off | State::Failed(_) => {
                let failed = matches!(state, State::Failed(_));
                s.text(
                    area.at(60., 0., w - 166., if failed { 26. } else { area.h }),
                    label,
                    t.fg,
                    13.,
                );
                if let State::Failed(reason) = state {
                    s.text(area.at(60., 24., w - 166., 20.), reason, t.hint, 11.);
                }
                let b = area.at(w - 98., 7., 86., area.h - 14.);
                let over = self.hit(Hit::Mixer(Action::Enable(source)), b);
                s.fill(b, if over { t.active } else { t.hover });
                s.center(b, if failed { "再試行" } else { "調節する" }, t.fg, 12.);
            }
            State::Checking | State::Unsupported => {
                s.text(area.at(60., 0., w - 179., area.h), label, t.fg, 13.);
                s.center(
                    area.at(w - 112., 0., 108., area.h),
                    if state == State::Checking {
                        "確認中…"
                    } else {
                        "非対応"
                    },
                    t.hint,
                    12.,
                );
            }
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn slider_drag_clamps_to_the_drawn_track() {
        let track = r(57., 100., 248., 30.);
        for (x, expected) in [(-15., 0), (61., 0), (181., 50), (301., 100), (700., 100)] {
            assert_eq!(percentage(track, x), expected);
        }
    }

    #[test]
    fn short_panels_page_without_losing_the_last_app() {
        let mut panel = Panel::default();
        for i in 0..4 {
            panel
                .rows
                .push((Source::example(&format!("/App{i}.app"), "App"), State::Off));
        }
        assert_eq!(panel.measure(760.), (360., 324.));
        assert!(panel.measure(280.).1 <= 280.);
        assert_eq!(panel.slots, 2);
        panel.page(true);
        assert_eq!(panel.offset + panel.slots, 4);
        panel.rows.truncate(1);
        assert!(panel.measure(280.).1 <= 280.);
        assert_eq!(panel.offset, 0);
    }
}
