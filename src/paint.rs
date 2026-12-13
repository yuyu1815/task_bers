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
}
pub fn color(c: Color) -> Id {
    unsafe {
        msg_send![class!(NSColor),colorWithSRGBRed:((c>>16)&255) as f64/255.,green:((c>>8)&255) as f64/255.,blue:(c&255) as f64/255.,alpha:1.0f64]
    }
}
pub fn font(size: f64, bold: bool) -> Id {
    unsafe {
        msg_send![class!(NSFont),systemFontOfSize:size,weight:if bold {0.23f64}else{-0.12f64}]
    }
}
impl Scene {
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
    pub fn glyph(&mut self, name: &str, a: Rect, c: Color) {
        let mut line = |pts: &[(f64, f64)]| self.path(a, pts, c, 1.35);
        match name {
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
                    1.45,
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
            "wifi" => {
                for radius in [5., 10., 15.] {
                    let points: Vec<_> = (0..=18)
                        .map(|i| {
                            let v = -0.74 + i as f64 * 1.48 / 18.;
                            (10. + radius * v.sin(), 18. - radius * v.cos())
                        })
                        .collect();
                    line(&points);
                }
                self.0.push(Paint::Circle(
                    a.at(a.w * 0.43, a.h * 0.82, a.w * 0.14, a.h * 0.14),
                    c,
                    0.,
                ));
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
            "close" => {
                line(&[(3., 3.), (17., 17.)]);
                line(&[(17., 3.), (3., 17.)]);
            }
            _ => {}
        }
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
                    Paint::Circle(a, c, t) => {
                        let path: Id =
                            msg_send![class!(NSBezierPath),bezierPathWithOvalInRect:rect(*a)];
                        draw_path(&path, *c, *t);
                    }
                    Paint::Text(a, s, c, size, center, bold) => {
                        if a.w < 1. || a.h < 1. {
                            continue;
                        }
                        let attr: Id = msg_send![class!(NSMutableDictionary), dictionary];
                        let _: () = msg_send![&*attr,setObject:&*color(*c),forKey:&*ns("NSColor")];
                        let _: () =
                            msg_send![&*attr,setObject:&*font(*size,*bold),forKey:&*ns("NSFont")];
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
