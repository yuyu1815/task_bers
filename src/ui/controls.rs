//! Quick access to the Mac's actual controls. The status area remains
//! user-customizable, so no action depends on a fixed tray index.
use super::{Bar, Fly, Hit, Network};
use crate::{
    brightness::Level,
    menu::{BATTERY_URL, BT_URL, DISPLAY_URL, SOUND_URL, SYSTEM_URL},
    paint::{Scene, Theme},
    sound,
    status::Battery,
};
use tenbar::{
    layout::{Item, r},
    tray::Source,
};

const ACCESSIBILITY: &str = "x-apple.systempreferences:com.apple.Accessibility-Settings.extension";
const CAPTIONS: &str =
    "x-apple.systempreferences:com.apple.Accessibility-Settings.extension?Captioning";
const FOCUS: &str = "x-apple.systempreferences:com.apple.Focus-Settings.extension";

impl Bar {
    pub(super) fn quick_panel(&mut self, panel: Fly) {
        let source = match panel {
            Fly::Battery => Source::Power,
            Fly::Actions => Source::Actions,
            Fly::Control => Source::Control,
            Fly::Sound => Source::Sound,
            Fly::Network => Source::Network,
            _ => return,
        };
        let item = self
            .config
            .tray
            .iter()
            .enumerate()
            .find(|(_, e)| e.source == source && e.enabled)
            .map(|(i, e)| e.source.item(i))
            .unwrap_or(self.anchor.unwrap_or(Item::Clock));
        self.switch(panel, item);
    }

    /// Opening a panel and the periodic poll must agree on the presence
    /// of the tray item. Keep the last valid reading through IOKit errors.
    pub(super) fn refresh_battery(&mut self, now: std::time::Instant) -> bool {
        self.battery_read = now;
        let Ok(value) = Battery::read() else {
            self.battery_retry = true;
            return false;
        };
        if !self.battery_retry && self.battery == value {
            return false;
        }
        if self.battery_retry || self.battery.is_some() != value.is_some() {
            if self.fly == Fly::Tray {
                self.dismiss();
            }
            let anchor = match self.anchor {
                Some(Item::Extra(i)) => self.config.tray.get(i).map(|e| e.source.clone()),
                _ => None,
            };
            tenbar::tray::power(&mut self.config.tray, value.is_some());
            if let Some(source) = anchor {
                self.anchor = self
                    .config
                    .tray
                    .iter()
                    .position(|e| e.source == source)
                    .map(Item::Extra)
                    .or(Some(Item::Clock));
            }
            self.regroup();
        }
        self.battery_retry = false;
        self.battery = value;
        self.draw_bar();
        self.refresh_preferences();
        true
    }

    pub(super) fn prepare_controls(&mut self, control: bool) -> (f64, f64) {
        if !self.demo {
            self.refresh_battery(std::time::Instant::now());
        }
        if !control {
            return (360., 222.);
        }
        if self.demo {
            self.brightness = Some(Level::fixture());
        } else {
            self.brightness = Level::sample(self.config.display);
            self.sound = sound::read();
            self.refresh_output();
        }
        (368., 374.)
    }

    pub(super) fn poll_controls(&mut self, info_changed: bool) {
        let route_changed = self.refresh_output();
        let level = if self.popup_down == Some(Hit::Brightness) {
            self.brightness
        } else {
            Level::sample(self.config.display)
        };
        if level != self.brightness || info_changed || route_changed {
            self.brightness = level;
            self.draw_popup()
        }
    }

    fn set_brightness(&mut self, value: f32) {
        if let Some(level) = &mut self.brightness {
            if !level.adjust(self.config.display, value, self.demo) {
                self.brightness = None;
                self.popup_down = None;
                self.panel_focus = None;
            }
            self.draw_popup();
        }
    }

    pub(super) fn brightness_at(&mut self, x: f64) {
        if let Some((_, b)) = self.hits.iter().find(|(h, _)| *h == Hit::Brightness) {
            self.set_brightness(((x - b.x) / b.w) as f32);
        }
    }

    pub(super) fn brightness_key(&mut self, code: u16) -> bool {
        if self.panel_focus != Some(Hit::Brightness) || !matches!(code, 123..=126) {
            return false;
        }
        if let Some(level) = self.brightness {
            let delta = if matches!(code, 124 | 126) {
                0.02
            } else {
                -0.02
            };
            self.set_brightness(level.value + delta);
        }
        true
    }

    pub(crate) fn battery_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        s.background(r(0., 0., w, h), t.bg, 0.94);
        let accent = if self.config.light {
            t.accent
        } else {
            0x82dcff
        };
        let compact = h < 206.;
        if let Some(b) = self.battery {
            let icon = r(19., 31., 45., 22.);
            s.border(icon, t.fg, 2.);
            s.fill(icon.at(45., 8., 3., 6.), t.fg);
            let ink = if b.percent <= 10 && !b.plugged {
                0xe84a39
            } else {
                t.fg
            };
            s.fill(
                icon.at(4., 4., (37. * f64::from(b.percent) / 100.).round(), 14.),
                ink,
            );
            s.text(r(78., 7., 118., 68.), format!("{}%", b.percent), t.fg, 36.);
            let side = if b.percent >= 100 { 196. } else { 176. };
            s.text(r(side, 14., w - side - 9., 26.), b.state(), t.fg, 13.);
            s.text(r(side, 40., w - side - 9., 26.), b.estimate(), t.hint, 12.);
            let progress = r(19., if compact { 74. } else { 86. }, w - 38., 5.);
            s.pill(progress, t.line);
            s.pill(
                progress.at(
                    0.,
                    0.,
                    (progress.w * f64::from(b.percent) / 100.).round(),
                    5.,
                ),
                if b.plugged {
                    0x2fa562
                } else if b.percent <= 10 {
                    ink
                } else {
                    accent
                },
            );
            let label_y = if compact { 81. } else { 105. };
            s.glyph(
                "leaf",
                r(20., label_y + 11., 19., 19.),
                if b.low_power { accent } else { t.hint },
            );
            s.text(r(49., label_y, w - 140., 40.), "低電力モード", t.fg, 14.);
            s.center(
                r(w - 79., label_y, 64., 40.),
                if b.low_power { "オン" } else { "オフ" },
                if b.low_power { accent } else { t.hint },
                14.,
            );
        } else {
            s.text(
                r(18., 16., w - 36., 56.),
                "バッテリー情報を取得できません",
                t.hint,
                14.,
            );
        }
        let height = if compact { 38. } else { 58. };
        let link = r(0., h - height, w, height);
        if self.hit(Hit::Url(BATTERY_URL), link) {
            s.fill(link, t.hover);
        }
        s.fill(link.at(0., 0., w, 1.), t.line);
        s.text(
            link.at(19., 0., w - 60., height),
            "バッテリーと電源モードの設定",
            accent,
            14.,
        );
        s.glyph(
            "right",
            link.at(w - 35., (height - 16.) / 2., 16., 16.),
            accent,
        );
    }

    pub(crate) fn control_scene(&mut self, s: &mut Scene, t: &Theme, w: f64, h: f64) {
        let light = self.config.light;
        let accent = if light { 0x0067b4 } else { 0x52c2ff };
        let active_fg = if light { 0xffffff } else { 0x001e2d };
        let tile = if light { 0xe1e5e8 } else { 0x343434 };
        let main = r(0., 0., w, h);
        s.background(main, t.panel, 0.95);
        let footer_h = (h * 0.148).clamp(34., 54.);
        let controls_h = (h * 0.305).min(114.);
        let top = h - footer_h - controls_h;
        let stride = (top - 20.) / 2.;
        let tw = (w - 40.) / 3.;
        let network = match self.network {
            Network::Wifi => "Wi-Fi",
            Network::Wired => "有線 LAN",
            _ => "ネットワーク",
        };
        let power = if self.battery.is_some() {
            (
                "低電力モード",
                "leaf",
                self.battery.is_some_and(|b| b.low_power),
                Hit::Url(BATTERY_URL),
            )
        } else {
            ("アクション", "actions", false, Hit::Panel(Fly::Actions))
        };
        let items = [
            (
                network,
                self.network.glyph(),
                !matches!(self.network, Network::Unknown | Network::Offline),
                Hit::Panel(Fly::Network),
            ),
            ("Bluetooth", "bluetooth", false, Hit::Url(BT_URL)),
            ("集中モード", "moon", false, Hit::Url(FOCUS)),
            (
                "アクセシビリティ",
                "accessibility",
                false,
                Hit::Url(ACCESSIBILITY),
            ),
            power,
            ("字幕", "captions", false, Hit::Url(CAPTIONS)),
        ];
        for (i, (label, icon, active, action)) in items.into_iter().enumerate() {
            let b = r(
                12. + (i % 3) as f64 * (tw + 8.),
                13. + (i / 3) as f64 * stride,
                tw,
                stride - 5.,
            );
            let compact = b.h < 48.;
            let face = if compact {
                b
            } else {
                b.at(0., 0., tw, b.h - 25.)
            };
            let hot = self.hit(action, b);
            let ink = if active { active_fg } else { t.fg };
            s.fill(
                face,
                if active {
                    accent
                } else if hot {
                    t.active
                } else {
                    tile
                },
            );
            if hot {
                s.border(face, t.fg, 1.);
            }
            if compact {
                s.glyph(icon, face.at(0., 0., 24., face.h).center(14., 14.), ink);
                s.center(face.at(22., 0., tw - 24., face.h), label, ink, 10.);
                continue;
            }
            s.glyph(icon, face.center(20., 20.), ink);
            s.glyph(
                "right",
                face.at(tw - 22., 0., 18., face.h).center(11., 11.),
                ink,
            );
            s.center(b.at(0., b.h - 25., tw, 25.), label, t.fg, 12.);
        }
        s.fill(r(0., top, w, 1.), t.line);
        let step = controls_h / 2.;
        for (i, (icon, value, action)) in [
            ("sun", self.brightness.map(|b| b.value), Hit::Brightness),
            (self.sound_glyph(), self.sound.map(|(v, _)| v), Hit::Volume),
        ]
        .into_iter()
        .enumerate()
        {
            let row = r(8., top + i as f64 * step, w - 16., step);
            let left = row.at(0., 0., 42., step);
            let right = row.at(row.w - 44., 0., 44., step);
            let is_sound = i == 1;
            let arrow = if is_sound {
                Hit::Panel(Fly::Sound)
            } else {
                Hit::Url(DISPLAY_URL)
            };
            if let Some(value) = value {
                if is_sound && self.can_mute && self.hit(Hit::Mute, left) {
                    s.fill(left.inset(4.), t.hover);
                }
                let track = row.at(51., 0., row.w - 104., row.h);
                let hot = self.hit(action, track);
                let px = (track.w * f64::from(value)).round();
                let y = (track.h / 2.).round();
                s.pill(
                    track.at(0., y - 2., track.w, 4.),
                    if light { 0x959595 } else { 0x838383 },
                );
                s.pill(track.at(0., y - 2., px, 4.), accent);
                s.dot(track.at(px - 10., y - 10., 20., 20.), t.line);
                s.dot(
                    track.at(px - 6., y - 6., 12., 12.),
                    if hot { t.fg } else { accent },
                );
                if self.hit(arrow, right) {
                    s.fill(right.inset(4.), t.hover);
                }
            } else {
                if self.hit(arrow, row) {
                    s.fill(row.inset(3.), t.hover);
                }
                s.text(
                    row.at(51., 0., row.w - 104., row.h),
                    if is_sound {
                        "音量ミキサーを開く"
                    } else {
                        "ディスプレイの設定を開く"
                    },
                    t.accent,
                    13.,
                );
            }
            s.glyph(icon, left.center(18., 18.), t.fg);
            s.glyph("right", right.center(14., 14.), t.hint);
        }
        let footer = r(0., h - footer_h, w, footer_h);
        s.fill(footer, t.bg);
        s.fill(footer.at(0., 0., w, 1.), t.line);
        let status = footer.at(8., 3., w - 75., footer_h - 6.);
        let settings = footer.at(w - 56., 3., 50., footer_h - 6.);
        let target = if self.battery.is_some() {
            Hit::Panel(Fly::Battery)
        } else {
            Hit::Url(SOUND_URL)
        };
        if self.hit(target, status) {
            s.fill(status, t.hover);
        }
        if let Some(b) = self.battery {
            s.battery(status.at(0., 0., 36., status.h), b, t.fg);
            s.text(
                status.at(39., 0., status.w - 43., status.h),
                b.label(),
                t.fg,
                12.,
            );
        } else {
            s.text(
                status.at(10., 0., status.w - 15., status.h),
                "サウンドの設定",
                t.fg,
                12.,
            );
        }
        if self.hit(Hit::Url(SYSTEM_URL), settings) {
            s.fill(settings, t.hover);
        }
        s.glyph("settings", settings.center(19., 19.), t.fg);
        s.border(main, t.line, 1.);
    }
}
