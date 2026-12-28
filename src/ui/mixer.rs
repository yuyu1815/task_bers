//! The blue strip controls the current output. The rows below control
//! individual playback clients. All hits carry a source identity, so a
//! disappearing app cannot redirect a drag to the next row.
use super::{Bar, Fly, Hit, Pointer, Rect, r};
use crate::{
    paint::{BLUE, Scene, Theme, WHITE},
    sound::{Level, Permission, Source},
};
use tenbar::model::Config;

const HEAD: f64 = 86.;
const ROW: f64 = 50.;
const FOOT: f64 = 38.;
const PAGE: f64 = 30.;
const NOTICE: f64 = 96.;
const PRIVACY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Recheck,
    Slider(Source),
    Mute(Source),
    Page(bool),
    Reset,
}

#[derive(Clone, PartialEq)]
struct Row {
    source: Source,
    level: Level,
    problem: Option<&'static str>,
}

#[derive(Default, PartialEq)]
pub struct Panel {
    rows: Vec<Row>,
    permission: Permission,
    pending: Option<(String, Level)>,
    has_saved: bool,
    problem: Option<&'static str>,
    offset: usize,
    slots: usize,
}

impl Panel {
    fn footer(&self) -> f64 {
        if self.permission == Permission::Blocked {
            NOTICE
        } else {
            FOOT
        }
    }

    fn measure(&mut self, available: f64) -> (f64, f64) {
        let count = self.rows.len().clamp(1, 8);
        let height = available - HEAD - self.footer();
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
        (360., HEAD + self.footer() + ROW * self.slots as f64 + pages)
    }

    pub(super) fn level(&self, source: &Source) -> Option<Level> {
        self.rows
            .iter()
            .find(|row| row.source.key == source.key)
            .map(|row| row.level)
    }

    fn page(&mut self, forward: bool) {
        let last = self.rows.len().saturating_sub(self.slots);
        self.offset = if forward {
            (self.offset + self.slots).min(last)
        } else {
            self.offset.saturating_sub(self.slots)
        };
    }

    fn edit(&mut self, source: &Source, level: Level) -> bool {
        let Some(row) = self.rows.iter_mut().find(|r| r.source.key == source.key) else {
            return false;
        };
        let retry =
            self.permission == Permission::Blocked && level.adjusted() && self.pending.is_none();
        if row.level == level && row.problem.is_none() && !retry {
            return false;
        }
        row.level = level;
        row.problem = None;
        self.pending = Some((source.key.clone(), level));
        true
    }

    fn commit(&mut self, config: &mut Config, permission: Permission) -> bool {
        let mut changed = false;
        if let Some((key, level)) = self.pending.take() {
            changed = if level.adjusted() {
                config.app_volumes.insert(key, level) != Some(level)
            } else {
                config.app_volumes.remove(&key).is_some()
            };
        }
        let verified = match permission {
            Permission::Allowed => true,
            Permission::Blocked => false,
            _ => config.mixer_verified,
        };
        if verified != config.mixer_verified {
            config.mixer_verified = verified;
            changed = true;
        }
        changed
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
                panel.rows.push(Row {
                    source: Source::example(path, name),
                    level: Level { value, muted },
                    problem: None,
                });
            }
            panel.permission = Permission::Allowed;
            panel.has_saved = true;
        } else {
            let view = self.mix.snapshot();
            panel.permission = view.permission;
            panel.problem = view.problem;
            panel.has_saved = !self.config.app_volumes.is_empty();
            panel.rows = view
                .rows
                .into_iter()
                .map(|(source, problem)| {
                    let level = self
                        .config
                        .app_volumes
                        .get(&source.key)
                        .copied()
                        .unwrap_or_default();
                    Row {
                        source,
                        level,
                        problem,
                    }
                })
                .collect();
        }
        panel
    }

    pub(crate) fn prepare_mixer(&mut self) -> (f64, f64) {
        if !self.demo {
            self.mix.panel(true, &self.running);
        }
        self.mixer = self.mixer_snapshot();
        self.mixer_size()
    }

    // Keep drag values out of settings.json, even if a different feature
    // happens to save the configuration while the mouse is still down.
    pub(crate) fn finish_mixer(&mut self) {
        if self.demo {
            self.mixer.pending = None;
            return;
        }
        if self.mixer.commit(&mut self.config, self.mix.permission()) {
            self.persist();
        }
    }

    pub(crate) fn poll_mixer(&mut self) {
        if self.demo {
            return;
        }
        // Keep the hit targets in place until the pointer is released.
        if matches!(self.popup_down, Some(Hit::Mixer(_))) || !self.mix.updated() {
            return;
        }
        self.finish_mixer();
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
                .map(|r| &r.source.key)
                .ne(next.rows.iter().map(|r| &r.source.key))
            {
                self.panel_focus = None;
                self.hot = None;
            }
            self.mixer = next;
            self.resize_mixer();
        }
    }

    fn resize_mixer(&mut self) {
        let (w, h) = self.mixer_size();
        self.position(w, h);
        self.draw_popup();
    }

    fn change_level(&mut self, source: &Source, level: Level) {
        if self.mixer.edit(source, level) && !self.demo {
            self.mix.set(&source.key, level);
        }
        if !matches!(self.popup_down, Some(Hit::Mixer(Action::Slider(_)))) {
            self.finish_mixer();
        }
        self.mixer.has_saved = (!self.demo && !self.config.app_volumes.is_empty())
            || self.mixer.rows.iter().any(|r| r.level.adjusted());
        self.draw_popup();
    }

    pub(crate) fn mixer_action(&mut self, action: Action) {
        if self.fly != Fly::Sound {
            return;
        }
        match action {
            Action::Recheck => {
                if self.demo {
                    self.mixer.permission = Permission::Checking;
                    self.resize_mixer();
                } else {
                    self.mix.request_check();
                }
            }
            Action::Mute(source) | Action::Slider(source) => {
                if let Some(level) = self.mixer.level(&source) {
                    self.change_level(&source, level.toggled());
                }
            }
            Action::Reset => {
                self.panel_focus = None;
                self.mixer.pending = None;
                self.mixer.has_saved = false;
                for row in &mut self.mixer.rows {
                    row.level = Level::default();
                    row.problem = None;
                }
                if self.demo {
                    self.mixer.permission = Permission::Unknown;
                } else {
                    self.mix.reset();
                    self.config.app_volumes.clear();
                    self.persist();
                }
                self.resize_mixer();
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
        let compact = h < HEAD + ROW + self.mixer.footer() + if paged { PAGE } else { 0. };
        // A four-row bar on a 320-point screen leaves just 160 points.
        let tight = compact && self.mixer.permission == Permission::Blocked;
        let (header, title, foot, page) = if tight {
            (50., 22., 58., 16.)
        } else if compact {
            (64., 30., FOOT, 20.)
        } else {
            (HEAD, 38., self.mixer.footer(), PAGE)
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
        s.text(
            head.at(10., 0., w - 54., head.h),
            label,
            t.fg,
            if tight { 13. } else { 15. },
        );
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
                if tight { 18. } else { 23. },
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
        let footer = (h - foot).max(header);
        let page_y = if paged { footer - page } else { footer };
        if n == 0 {
            s.text(
                r(14., header, w - 28., footer - header),
                self.mixer
                    .problem
                    .unwrap_or("アプリで音を再生すると、ここに表示されます"),
                t.hint,
                12.,
            );
        } else {
            let height = (page_y - header) / self.mixer.slots as f64;
            for i in 0..self.mixer.slots {
                let row = self.mixer.rows[self.mixer.offset + i].clone();
                let area = r(0., header + i as f64 * height, w, height);
                self.playback_row(s, t, area, row);
            }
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
        let reset = self.mixer.has_saved;
        let button_height = if tight { 24. } else { FOOT };
        let buttons = h - button_height;
        if self.mixer.permission == Permission::Blocked {
            let line = (foot - button_height - 4.) / 2.;
            let narrow = w < 340.;
            s.text(
                r(12., footer + 4., w - 24., line),
                "音量の個別調節には、システム音声の収録の許可が必要です",
                t.fg,
                if narrow { 10.5 } else { 11.5 },
            );
            s.text(
                r(12., footer + 4. + line, w - 24., line),
                "許可したのに変わらない場合は TenBar を開き直してください",
                t.hint,
                if narrow { 10. } else { 11. },
            );
            for (hit, label, x, width) in [
                (Hit::Url(PRIVACY), "設定を開く", 6., 96.),
                (Hit::Mixer(Action::Recheck), "再確認", 108., 80.),
            ] {
                let button = r(x, buttons + 3., width, button_height - 6.);
                let over = self.hit(hit, button);
                s.fill(button, if over { t.active } else { t.hover });
                s.center(button, label, t.fg, 12.);
            }
        } else {
            let status = match self.mixer.permission {
                Permission::Checking => "収録の許可を確かめています",
                Permission::Unknown if reset => "つまみで収録許可を確認",
                Permission::Unknown if n > 0 => "つまみで音量を変更　・　アイコンで消音",
                _ if n == 0 => "アプリ別の音量",
                _ => "アイコンで消音・解除",
            };
            s.text(
                r(13., footer, w - if reset { 138. } else { 26. }, foot),
                self.mixer.problem.filter(|_| n > 0).unwrap_or(status),
                t.hint,
                11.5,
            );
        }
        if reset {
            let b = r(w - 124., buttons + 3., 117., button_height - 6.);
            if self.hit(Hit::Mixer(Action::Reset), b) {
                s.fill(b, t.hover);
            }
            s.center(b, "すべて元に戻す", t.accent, 12.);
        }
    }

    fn playback_row(&mut self, s: &mut Scene, t: &Theme, area: Rect, row: Row) {
        let Row {
            source,
            level,
            problem,
        } = row;
        let icon = area.at(6., 2., 46., area.h - 4.);
        if self.hit(Hit::Mixer(Action::Mute(source.clone())), icon) {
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
        if level.muted {
            let badge = icon.at(24., icon.h - 17., 17., 17.);
            s.dot(badge, 0xba2630);
            s.glyph("close", badge.center(11., 11.), WHITE);
        }
        let top = if area.h < 42. { 16. } else { 20. };
        if let Some(reason) = problem {
            s.text(area.at(60., 0., w - 255., top), label, t.hint, 11.5);
            s.text(area.at(w - 192., 0., 140., top), reason, t.accent, 10.5);
        } else {
            s.text(area.at(60., 0., w - 118., top), label, t.hint, 11.5);
        }
        let track = area.at(57., top, w - 112., area.h - top - 2.);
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

    #[cfg(debug_assertions)]
    pub(super) fn mixer_example(&mut self, permission: Permission) {
        self.mixer.permission = permission;
        self.resize_mixer();
    }

    #[cfg(debug_assertions)]
    pub(super) fn mixer_error_example(&mut self, unsupported: bool) {
        if unsupported {
            self.mixer = Panel {
                problem: Some(crate::sound::UNSUPPORTED),
                ..Default::default()
            };
        } else {
            self.mixer.rows[0].problem = Some(crate::sound::FAILED);
            self.mixer.problem = Some(crate::sound::ORIGINAL_VOLUME);
        }
        self.resize_mixer();
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_slider_can_retry_its_current_value_once_per_drag() {
        let source = Source::example("/Music.app", "Music");
        let level = Level::new(50);
        let mut panel = Panel {
            rows: vec![Row {
                source: source.clone(),
                level,
                problem: None,
            }],
            permission: Permission::Blocked,
            ..Default::default()
        };
        assert!(panel.edit(&source, level));
        assert!(!panel.edit(&source, level));
        let mut config = Config {
            mixer_verified: true,
            ..Default::default()
        };
        panel.commit(&mut config, Permission::Unknown);
        assert!(config.mixer_verified);
        assert!(panel.edit(&source, level));
    }

    #[test]
    fn one_commit_keeps_only_the_final_drag_value_and_actual_permission() {
        let mut config = Config::default();
        let mut panel = Panel::default();
        let source = Source::example("/Music.app", "Music");
        panel.rows.push(Row {
            source: source.clone(),
            level: Level::default(),
            problem: None,
        });
        for value in [92, 84, 63, 41] {
            assert!(panel.edit(&source, Level::new(value)));
            assert_eq!(panel.level(&source), Some(Level::new(value)));
            assert!(config.app_volumes.is_empty());
        }
        assert!(panel.commit(&mut config, Permission::Checking));
        assert_eq!(config.app_volumes[&source.key], Level::new(41));
        assert!(!config.mixer_verified);
        assert!(!panel.commit(&mut config, Permission::Checking));
        assert!(panel.commit(&mut config, Permission::Allowed));
        assert!(config.mixer_verified);
        assert!(panel.edit(&source, Level::new(100).toggled()));
        assert!(panel.commit(&mut config, Permission::Unknown));
        assert!(config.app_volumes[&source.key].muted && config.mixer_verified);
        assert!(panel.edit(&source, Level::default()));
        assert!(panel.commit(&mut config, Permission::Blocked));
        assert!(config.app_volumes.is_empty() && !config.mixer_verified);
    }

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
            panel.rows.push(Row {
                source: Source::example(&format!("/App{i}.app"), "App"),
                level: Level::default(),
                problem: None,
            });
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
