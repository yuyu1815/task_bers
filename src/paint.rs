//! Small retained display list. Redrawing an exposed panel never enumerates
//! processes, queries accessibility or reads the application directory.
use crate::mac::{Id, ns, rect};
use objc2::{class, msg_send, runtime::AnyObject};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tenbar::layout::{Rect, r};

pub type Color = u32;
pub const WHITE: Color = 0xffffff;
pub const BLUE: Color = 0x0078d7;
pub const ACCENT: Color = 0x76b9ed;
pub struct Theme {
    pub bg: Color,
    pub panel: Color,
    pub fg: Color,
    pub hint: Color,
    pub hover: Color,
    pub active: Color,
    pub accent: Color,
    pub line: Color,
}
impl Theme {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                bg: 0xf2f2f2,
                panel: 0xf5f5f5,
                fg: 0x151515,
                hint: 0x474747,
                hover: 0xdcdcdc,
                active: 0xcacaca,
                accent: 0x005a9e,
                line: 0xcccccc,
            }
        } else {
            Self {
                bg: 0x1c1c1c,
                panel: 0x242424,
                fg: WHITE,
                hint: 0xc6c6c6,
                hover: 0x3a3a3a,
                active: 0x505050,
                accent: ACCENT,
                line: 0x494949,
            }
        }
    }
}
#[derive(Default)]
pub struct Scene(Vec<Paint>);
enum Paint {
    Background(Rect, Color, f64),
    Fill(Rect, Color),
    Text(Rect, String, Color, f64, bool, bool),
    Image(Rect, Id, NSRect),
    Shape(Vec<NSPoint>, Color, f64),
    Circle(Rect, Color, f64),
    Pill(Rect, Color, f64),
    Clip(Rect),
    Unclip,
}
pub fn color(c: Color) -> Id {
    unsafe {
        msg_send![class!(NSColor),colorWithSRGBRed:((c>>16)&255) as f64/255.,green:((c>>8)&255) as f64/255.,blue:(c&255) as f64/255.,alpha:1.0f64]
    }
}
pub fn font(size: f64, bold: bool) -> Id {
    // The system fallback for Japanese varies with the preferred language.
    // Pick explicit weights for small UI labels and light Settings titles.
    let face = if bold {
        "HiraginoSans-W5"
    } else if size >= 20. {
        "HiraginoSans-W2"
    } else {
        "HiraginoSans-W3"
    };
    unsafe {
        let selected: Option<Id> = msg_send![class!(NSFont),fontWithName:&*ns(face),size:size];
        selected.unwrap_or_else(
            || msg_send![class!(NSFont),systemFontOfSize:size,weight:if bold {0.23f64}else{0.0f64}],
        )
    }
}
fn text_style(s: &str, c: Color, size: f64, bold: bool) -> Id {
    unsafe {
        let attr: Id = msg_send![class!(NSMutableDictionary), dictionary];
        let _: () = msg_send![&*attr,setObject:&*color(c),forKey:&*ns("NSColor")];
        let face: Id = if s.is_ascii() {
            msg_send![class!(NSFont),systemFontOfSize:size,weight:if bold{0.23f64}else{0.0f64}]
        } else {
            font(size, bold)
        };
        let _: () = msg_send![&*attr,setObject:&*face,forKey:&*ns("NSFont")];
        if !s.is_ascii() && !bold && (24.0..=27.0).contains(&size) {
            let tracking: Id = msg_send![class!(NSNumber),numberWithDouble:-2.65f64];
            let _: () = msg_send![&*attr,setObject:&*tracking,forKey:&*ns("NSKern")];
        }
        attr
    }
}

impl Scene {
    #[cfg(debug_assertions)]
    pub fn check_text_widths(&self) {
        for item in &self.0 {
            if let Paint::Text(frame, text, c, size, _, bold) = item {
                let style = text_style(text, *c, *size, *bold);
                let measured: NSSize = unsafe { msg_send![&*ns(text), sizeWithAttributes:&*style] };
                assert!(
                    measured.width <= frame.w,
                    "Truncated {text:?} ({measured:?} in {frame:?})"
                );
            }
        }
    }
    pub fn background(&mut self, a: Rect, c: Color, opacity: f64) {
        let base = Paint::Background(a, c, opacity);
        if matches!(self.0.first(), Some(Paint::Background(..))) {
            self.0[0] = base
        } else {
            self.0.insert(0, base)
        }
    }
    pub fn fill(&mut self, a: Rect, c: Color) {
        self.0.push(Paint::Fill(a, c))
    }
    pub fn clip(&mut self, b: Rect) {
        self.0.push(Paint::Clip(b));
    }
    pub fn unclip(&mut self) {
        self.0.push(Paint::Unclip);
    }
    pub fn dot(&mut self, b: Rect, c: Color) {
        self.0.push(Paint::Circle(b, c, 0.));
    }
    pub fn pill(&mut self, b: Rect, fg: Color) {
        self.0.push(Paint::Pill(b, fg, 0.));
    }
    pub fn toggle(&mut self, b: Rect, on: bool, enabled: bool, hover: bool) {
        let fg = if !enabled {
            0x969696
        } else if on {
            if hover { 0x0065b3 } else { BLUE }
        } else if hover {
            0x0a0a0a
        } else {
            0x575757
        };
        self.0.push(Paint::Pill(
            if on { b } else { b.inset(1.) },
            fg,
            if on { 0. } else { 2. },
        ));
        self.dot(
            b.at(if on { 29. } else { 5. }, 5., 10., 10.),
            if on { WHITE } else { fg },
        );
    }
    pub fn border(&mut self, a: Rect, c: Color, t: f64) {
        self.fill(a.at(0., 0., t, a.h), c);
        self.fill(a.at(a.w - t, 0., t, a.h), c);
        self.fill(a.at(0., 0., a.w, t), c);
        self.fill(a.at(0., a.h - t, a.w, t), c);
    }
    pub fn text(&mut self, a: Rect, s: impl Into<String>, c: Color, size: f64) {
        self.0.push(Paint::Text(a, s.into(), c, size, false, false))
    }
    pub fn heading(&mut self, a: Rect, s: impl Into<String>, c: Color, size: f64) {
        self.0.push(Paint::Text(a, s.into(), c, size, false, true))
    }
    pub fn center(&mut self, a: Rect, s: impl Into<String>, c: Color, size: f64) {
        self.0.push(Paint::Text(a, s.into(), c, size, true, false))
    }
    pub fn image(&mut self, a: Rect, img: Id) {
        self.0.push(Paint::Image(a, img, NSRect::default()))
    }
    #[cfg(debug_assertions)]
    pub fn detail(&mut self, x: f64, y: f64, part: Rect, img: Id) {
        let size: NSSize = unsafe { msg_send![&*img, size] };
        let src = r(part.x, size.height - part.y - part.h, part.w, part.h);
        self.0
            .push(Paint::Image(r(x, y, part.w, part.h), img, rect(src)))
    }
    fn path(&mut self, a: Rect, pts: &[(f64, f64)], c: Color, t: f64) {
        self.0.push(Paint::Shape(
            pts.iter()
                .map(|(x, y)| NSPoint::new(a.x + x * a.w / 20., a.y + y * a.h / 20.))
                .collect(),
            c,
            t,
        ));
    }
    pub fn battery(&mut self, b: Rect, value: crate::status::Battery, fg: Color) {
        let rect = b.center(17., 10.);
        self.border(rect.at(0., 0., 15., 10.), fg, 1.);
        self.fill(rect.at(15., 3., 2., 4.), fg);
        let w = (value.percent as f64 * 11. / 100.).round();
        if w > 0. {
            self.fill(
                rect.at(2., 2., w, 6.),
                if value.percent <= 10 && !value.plugged {
                    0xe54030
                } else {
                    fg
                },
            );
        }
        if value.plugged {
            self.path(
                b.center(13., 17.),
                &[(12., 1.), (6., 11.), (14., 11.), (8., 19.)],
                0x008b45,
                3.,
            );
            self.path(
                b.center(13., 17.),
                &[(12., 1.), (6., 11.), (14., 11.), (8., 19.)],
                WHITE,
                1.,
            );
        }
    }
    /// Windows 10's task view has a single pane, timeline and stop.
    /// Keep these at whole device-independent points for the 1x bar.
    pub fn task_view(&mut self, cell: Rect, color: Color) {
        let a = cell.center(16., 16.);
        self.border(a.at(0., 4., 11., 7.), color, 1.);
        // Only the inner edges of the neighboring panes are in view.
        for x in [0., 10.] {
            self.fill(a.at(x, 0., 1., 3.), color);
            self.fill(a.at(x, 12., 1., 3.), color);
        }
        for y in [2., 12.] {
            self.fill(a.at(0., y, 11., 1.), color);
        }
        self.fill(a.at(14., 0., 1., 3.), color);
        self.fill(a.at(13., 4., 3., 3.), color);
        self.fill(a.at(14., 8., 1., 7.), color);
    }
    pub fn glyph(&mut self, name: &str, a: Rect, c: Color) {
        let mut line = |pts: &[(f64, f64)]| self.path(a, pts, c, 1.35);
        match name {
            "battery" => {
                self.border(a.at(0., 5., a.w - 2., 10.), c, 1.);
                self.fill(a.at(2., 7., a.w - 8., 6.), c);
                self.fill(a.at(a.w - 2., 8., 2., 4.), c);
            }
            "back" => {
                line(&[(9., 2.), (1., 10.), (9., 18.)]);
                line(&[(1., 10.), (19., 10.)]);
            }
            "home" => {
                line(&[(0., 10.), (10., 1.), (20., 10.)]);
                line(&[
                    (3., 8.),
                    (3., 18.),
                    (8., 18.),
                    (8., 12.),
                    (12., 12.),
                    (12., 18.),
                    (17., 18.),
                    (17., 8.),
                ]);
            }
            "taskbar" => {
                line(&[(1., 6.), (19., 6.), (19., 14.), (1., 14.), (1., 5.5)]);
                line(&[(4., 8.), (4., 12.)]);
                line(&[(15., 8.), (15., 12.)]);
                line(&[(17., 8.), (17., 12.)]);
            }
            "clock" => {
                line(&[(10., 4.), (10., 10.), (14., 12.)]);
                self.0.push(Paint::Circle(a.inset(1.), c, 1.25));
            }
            "moon" => {
                line(&[
                    (8., 1.),
                    (5., 3.),
                    (2., 6.),
                    (1., 11.),
                    (3., 16.),
                    (8., 19.),
                    (13., 19.),
                    (17., 16.),
                    (19., 12.),
                    (15., 13.),
                    (10., 12.),
                    (7., 9.),
                    (6., 5.),
                    (8., 1.),
                ]);
            }
            "restart" => {
                let arc: Vec<_> = (0..=26)
                    .map(|i| {
                        let angle = 0.12 + 5.40 * i as f64 / 26.;
                        (10. + 8. * angle.cos(), 10. + 8. * angle.sin())
                    })
                    .collect();
                line(&arc);
                line(&[(10., 5.), (16., 5.), (16., 0.)]);
            }
            "accessibility" => {
                line(&[(1., 6.), (10., 8.), (19., 6.)]);
                line(&[(10., 8.), (10., 12.), (5., 19.)]);
                line(&[(10., 12.), (15., 19.)]);
                self.0.push(Paint::Circle(
                    a.at(a.w * 0.39, 0., a.w * 0.22, a.h * 0.22),
                    c,
                    1.2,
                ));
            }
            "captions" => {
                line(&[(1., 3.), (19., 3.), (19., 17.), (1., 17.), (1., 3.)]);
                for x in [4., 11.] {
                    line(&[(x, 11.), (x + 5., 11.)]);
                }
                line(&[(4., 14.), (16., 14.)]);
            }
            "leaf" => {
                line(&[
                    (5., 15.),
                    (3., 12.),
                    (3., 8.),
                    (6., 5.),
                    (11., 4.),
                    (18., 1.),
                    (18., 8.),
                    (16., 13.),
                    (12., 16.),
                    (8., 16.),
                    (5., 15.),
                ]);
                line(&[(1., 19.), (13., 8.)]);
            }
            "lock" => {
                line(&[(2., 9.), (18., 9.), (18., 19.), (2., 19.), (2., 8.5)]);
                line(&[
                    (5., 9.),
                    (5., 5.),
                    (6., 2.),
                    (8., 1.),
                    (12., 1.),
                    (14., 2.),
                    (15., 5.),
                    (15., 9.),
                ]);
                line(&[(10., 12.), (10., 16.)]);
            }
            "keyboard" => {
                line(&[(0., 4.), (20., 4.), (20., 16.), (0., 16.), (0., 3.5)]);
                for y in [7., 10.] {
                    for x in [2., 5.5, 9., 12.5, 16.] {
                        line(&[(x, y), (x + 1.75, y)]);
                    }
                }
                line(&[(5., 13.), (15., 13.)]);
            }
            "paint" => {
                line(&[(1., 5.), (6., 14.), (15., 9.), (10., 1.), (1., 5.)]);
                line(&[(3., 8.), (12., 4.)]);
                line(&[(9., 13.), (12., 18.), (15., 18.), (16., 16.), (13., 11.)]);
            }
            "tiles" => {
                for (x, y) in [(1., 2.), (1., 10.), (10., 2.), (10., 10.)] {
                    line(&[
                        (x, y),
                        (x + 7., y),
                        (x + 7., y + 6.),
                        (x, y + 6.),
                        (x, y - 0.5),
                    ]);
                }
            }
            "add" => {
                line(&[(10., 2.), (10., 18.)]);
                line(&[(2., 10.), (18., 10.)]);
            }
            "pencil" => {
                line(&[
                    (1., 19.),
                    (2., 14.),
                    (15., 1.),
                    (19., 5.),
                    (6., 18.),
                    (1., 19.),
                ]);
                line(&[(12., 4.), (16., 8.)]);
            }
            "arrowup" => {
                line(&[(3., 10.), (10., 3.), (17., 10.)]);
                line(&[(10., 3.), (10., 18.)]);
            }
            "arrowdown" => {
                line(&[(3., 10.), (10., 17.), (17., 10.)]);
                line(&[(10., 2.), (10., 17.)]);
            }
            "restore" => {
                line(&[(2., 6.), (14., 6.), (14., 18.), (2., 18.), (2., 5.5)]);
                line(&[(6., 6.), (6., 2.), (18., 2.), (18., 14.), (14., 14.)]);
            }
            "start" => {
                for p in [
                    &[(0., 3.), (8., 1.85), (8., 9.3), (0., 9.3)],
                    &[(9.25, 1.7), (20., 0.), (20., 9.3), (9.25, 9.3)],
                    &[(0., 10.6), (8., 10.6), (8., 18.15), (0., 17.)],
                    &[(9.25, 10.6), (20., 10.6), (20., 20.), (9.25, 18.3)],
                ] {
                    self.path(a, p, c, 0.)
                }
            }
            "search" => {
                line(&[(7., 13.), (0.7, 19.3)]);
                self.0.push(Paint::Circle(
                    a.at(a.w * 0.245, a.h * 0.04, a.w * 0.70, a.h * 0.70),
                    c,
                    if a.w <= 16.5 { 1.1 } else { 1.45 },
                ));
            }
            "view" => {
                line(&[(1., 4.), (1., 16.)]);
                line(&[(19., 4.), (19., 16.)]);
                line(&[(4., 4.), (16., 4.), (16., 16.), (4., 16.), (4., 3.5)]);
                line(&[(4., 7.), (16., 7.)]);
            }
            "pin" => {
                line(&[
                    (6., 6.),
                    (13., 13.),
                    (16., 10.),
                    (14., 8.),
                    (19., 3.),
                    (16., 0.),
                    (11., 5.),
                    (9., 3.),
                    (6., 6.),
                ]);
                line(&[(9.5, 9.5), (1., 18.)]);
            }
            "check" => line(&[(2., 10.), (8., 16.), (18., 4.)]),
            "minimize" => line(&[(2., 13.), (18., 13.)]),
            "maximize" => line(&[(2., 2.), (18., 2.), (18., 18.), (2., 18.), (2., 1.5)]),
            "tray" => line(&[(3., 13.), (10., 6.), (17., 13.)]),
            "down" => line(&[(3., 7.), (10., 14.), (17., 7.)]),
            "right" => line(&[(7., 3.), (14., 10.), (7., 17.)]),
            "actions" => line(&[
                (1., 2.),
                (19., 2.),
                (19., 15.),
                (14., 15.),
                (10., 19.),
                (10., 15.),
                (1., 15.),
                (1., 1.5),
            ]),
            "menu" => {
                for y in [4., 10., 16.] {
                    line(&[(1., y), (19., y)])
                }
            }
            "account" => {
                line(&[
                    (3., 18.),
                    (3.8, 15.5),
                    (5., 14.),
                    (7., 12.8),
                    (10., 12.4),
                    (13., 12.8),
                    (15., 14.),
                    (16.2, 15.5),
                    (17., 18.),
                ]);
                self.0.push(Paint::Circle(
                    a.at(a.w * 0.29, a.h * 0.09, a.w * 0.42, a.h * 0.42),
                    c,
                    1.2,
                ));
            }
            "picture" => {
                line(&[(1., 3.), (19., 3.), (19., 17.), (1., 17.), (1., 2.5)]);
                line(&[(1., 14.), (7., 8.), (15., 17.)]);
                line(&[(11., 12.), (14., 9.), (19., 14.)]);
                self.0.push(Paint::Circle(
                    a.at(a.w * 0.63, a.h * 0.27, a.w * 0.11, a.h * 0.11),
                    c,
                    0.,
                ))
            }
            "document" => {
                line(&[
                    (3., 1.),
                    (12., 1.),
                    (17., 6.),
                    (17., 19.),
                    (3., 19.),
                    (3., 0.5),
                ]);
                line(&[(12., 1.), (12., 6.), (17., 6.)]);
            }
            "open" => {
                line(&[(10., 4.), (3., 4.), (3., 17.), (16., 17.), (16., 10.)]);
                line(&[(9., 11.), (18., 2.)]);
                line(&[(12., 2.), (18., 2.), (18., 8.)]);
            }
            "folder" => {
                line(&[
                    (1., 3.),
                    (8., 3.),
                    (10., 5.),
                    (19., 5.),
                    (19., 17.),
                    (1., 17.),
                    (1., 2.5),
                ]);
                line(&[(1., 7.), (19., 7.)])
            }
            "network" => {
                line(&[(1., 3.), (19., 3.), (19., 15.), (1., 15.), (1., 2.5)]);
                line(&[(10., 15.), (10., 18.)]);
                line(&[(6., 18.), (14., 18.)]);
            }
            "wired" => {
                // Keep the Ethernet plug distinct from the desktop glyph.
                line(&[(8., 14.), (19., 14.), (19., 2.), (4., 2.), (4., 4.)]);
                line(&[(12., 14.), (12., 18.)]);
                line(&[(7., 18.), (17., 18.)]);
                line(&[(1., 6.), (7., 6.), (7., 11.), (1., 11.), (1., 5.5)]);
                line(&[(4., 11.), (4., 18.)]);
                line(&[(3., 6.), (3., 8.)]);
                line(&[(5., 6.), (5., 8.)]);
            }
            "bluetooth" => line(&[
                (4., 5.),
                (15., 15.),
                (9., 19.),
                (9., 1.),
                (15., 5.),
                (4., 15.),
            ]),
            "power" => {
                line(&[(10., 0.), (10., 10.)]);
                let pts: Vec<_> = (0..=30)
                    .map(|i| {
                        let v = 0.6 + i as f64 * 5.08 / 30.;
                        (10. + 8. * v.sin(), 11. - 8. * v.cos())
                    })
                    .collect();
                line(&pts)
            }
            "wifi" => self.wifi_signal(a, 3, c, c),
            "wifi-refresh" => {
                line(&[(18., 2.), (18., 8.), (12., 8.)]);
                let arc: Vec<_> = (0..=32)
                    .map(|i| {
                        let theta = -0.35 - i as f64 * 5.6 / 32.;
                        (10. + 8. * theta.cos(), 10. + 8. * theta.sin())
                    })
                    .collect();
                line(&arc);
            }
            "offline" => {
                line(&[(3., 6.), (17., 6.)]);
                line(&[(1., 10.), (19., 10.)]);
                line(&[(3., 14.), (17., 14.)]);
                self.0.push(Paint::Circle(a.inset(1.), c, 1.1));
                self.0
                    .push(Paint::Circle(a.center(a.w * 0.48, a.h - 2.), c, 1.1));
            }
            "sound" | "mute" | "quiet" | "medium" => {
                line(&[
                    (1., 7.),
                    (4., 7.),
                    (9., 3.),
                    (9., 17.),
                    (4., 13.),
                    (1., 13.),
                    (1., 6.5),
                ]);
                if name == "mute" {
                    line(&[(12., 7.), (19., 14.)]);
                    line(&[(12., 14.), (19., 7.)]);
                }
                let waves = match name {
                    "mute" => 0,
                    "quiet" => 1,
                    "medium" => 2,
                    _ => 3,
                };
                for radius in [4., 7., 10.].into_iter().take(waves) {
                    let pts: Vec<_> = (0..=12)
                        .map(|i| {
                            let v = -0.8 + i as f64 * 1.6 / 12.;
                            (9. + radius * v.cos(), 10. + radius * v.sin())
                        })
                        .collect();
                    line(&pts)
                }
            }
            "sun" => {
                for i in 0..8 {
                    let t = i as f64 * std::f64::consts::FRAC_PI_4;
                    let (u, v) = t.sin_cos();
                    line(&[(10. + 7. * u, 10. + 7. * v), (10. + 10. * u, 10. + 10. * v)])
                }
                self.0
                    .push(Paint::Circle(a.center(a.w * 0.45, a.h * 0.45), c, 1.3));
            }
            "settings" => {
                for i in 0..8 {
                    let t = i as f64 * std::f64::consts::FRAC_PI_4;
                    let u = t.cos();
                    let v = t.sin();
                    line(&[(10. + 7. * u, 10. + 7. * v), (10. + 10. * u, 10. + 10. * v)])
                }
                for k in [0.7, 0.3] {
                    self.0
                        .push(Paint::Circle(a.center(a.w * k, a.h * k), c, 1.5))
                }
            }
            "quit" => {
                line(&[(4., 16.), (16., 4.)]);
                self.0
                    .push(Paint::Circle(a.center(a.w * 0.92, a.h * 0.92), c, 1.35));
            }
            "incognito" => {
                line(&[(1., 9.), (19., 9.)]);
                line(&[(4., 9.), (6., 2.), (10., 3.), (14., 2.), (16., 9.)]);
                line(&[(9., 14.), (11., 14.)]);
                for x in [0.15, 0.55] {
                    self.0.push(Paint::Circle(
                        a.at(a.w * x, a.h * 0.58, a.w * 0.30, a.h * 0.30),
                        c,
                        1.25,
                    ));
                }
            }
            "close" => {
                line(&[(3., 3.), (17., 17.)]);
                line(&[(17., 3.), (3., 17.)]);
            }
            _ => {}
        }
    }
    pub fn wifi_signal(&mut self, a: Rect, bars: usize, fg: Color, dim: Color) {
        for (i, radius) in [5., 10., 15.].into_iter().enumerate() {
            let points: Vec<_> = (0..=18)
                .map(|j| {
                    let v = -0.74 + j as f64 * 1.48 / 18.;
                    (10. + radius * v.sin(), 18. - radius * v.cos())
                })
                .collect();
            self.path(a, &points, if i < bars { fg } else { dim }, 1.35);
        }
        self.dot(a.at(a.w * 0.43, a.h * 0.82, a.w * 0.14, a.h * 0.14), fg);
    }
    pub fn draw(&self, translucent: bool) {
        unsafe {
            for p in &self.0 {
                match p {
                    Paint::Background(a, c, opacity) => {
                        let tint = color(*c);
                        let brush: Id = if translucent {
                            msg_send![&*tint,colorWithAlphaComponent:*opacity]
                        } else {
                            tint
                        };
                        let _: () = msg_send![&*brush, setFill];
                        let _: () = msg_send![class!(NSBezierPath),fillRect:rect(*a)];
                    }
                    Paint::Fill(a, c) => {
                        let _: () = msg_send![&*color(*c), setFill];
                        let _: () = msg_send![class!(NSBezierPath),fillRect:rect(*a)];
                    }
                    Paint::Image(a, img, source) => {
                        let nil = std::ptr::null::<AnyObject>();
                        let _: () = msg_send![&**img,drawInRect:rect(*a),fromRect:*source,operation:2usize,fraction:1.0f64,respectFlipped:true,hints:nil];
                    }
                    Paint::Shape(pts, c, t) => {
                        let path: Id = msg_send![class!(NSBezierPath), bezierPath];
                        let _: () = msg_send![&*path,moveToPoint:pts[0]];
                        for pt in &pts[1..] {
                            let _: () = msg_send![&*path,lineToPoint:*pt];
                        }
                        draw_path(&path, *c, *t);
                    }
                    Paint::Clip(a) => {
                        let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
                        let _: () = msg_send![class!(NSBezierPath),clipRect:rect(*a)];
                    }
                    Paint::Unclip => {
                        let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
                    }
                    Paint::Pill(a, c, t) => {
                        let path: Id = msg_send![class!(NSBezierPath),bezierPathWithRoundedRect:rect(*a),xRadius:a.h.min(a.w)/2.,yRadius:a.h.min(a.w)/2.];
                        draw_path(&path, *c, *t);
                    }
                    Paint::Circle(a, c, t) => {
                        let path: Id =
                            msg_send![class!(NSBezierPath),bezierPathWithOvalInRect:rect(*a)];
                        draw_path(&path, *c, *t);
                    }
                    Paint::Text(a, s, c, size, center, bold) => {
                        if a.w < 1. || a.h < 1. {
                            continue;
                        }
                        let attr = text_style(s, *c, *size, *bold);
                        let text = ns(&s.replace(['\n', '\r'], " "));
                        let sz: NSSize = msg_send![&*text,sizeWithAttributes:&*attr];
                        let x = if *center {
                            ((a.w - sz.width) / 2.).floor().max(0.)
                        } else {
                            0.
                        };
                        let b = r(
                            a.x + x,
                            a.y + ((a.h - sz.height) / 2.).round(),
                            a.w - x,
                            sz.height.ceil() + 1.,
                        );
                        if sz.width > a.w {
                            let style: Id = msg_send![class!(NSMutableParagraphStyle), new];
                            let _: () = msg_send![&*style,setLineBreakMode:4usize];
                            let _: () =
                                msg_send![&*attr,setObject:&*style,forKey:&*ns("NSParagraphStyle")];
                        }
                        let _: () = msg_send![&*text,drawInRect:rect(b),withAttributes:&*attr];
                    }
                }
            }
        }
    }
}
fn draw_path(path: &AnyObject, c: Color, t: f64) {
    unsafe {
        let _: () = msg_send![&*color(c), set];
        if t == 0. {
            let _: () = msg_send![path, fill];
        } else {
            let _: () = msg_send![path,setLineWidth:t];
            let _: () = msg_send![path, stroke];
        }
    }
}
