//! Exercise the same views and event handlers as the live Settings window.
//! Only the fixture model is mutated. No applications or permissions are opened.
use super::*;
pub(crate) fn run() {
    let mut bar = Bar::new(std::path::PathBuf::new(), true);
    bar.screen = r(0., 0., 1200., 800.);
    bar.show_preferences(Page::Taskbar);
    let mut p = bar.preferences.take().unwrap();
    p.panel.set(r(0., 0., 1000., 760.));
    for (page, name) in [
        (Page::Home, "settings-home"),
        (Page::Taskbar, "preferences"),
        (Page::Icons, "icons"),
        (Page::Area, "area"),
        (Page::System, "systems"),
        (Page::Extras, "extras"),
        (Page::Keys, "shortcuts"),
        (Page::Access, "test-access"),
        (Page::Colors, "test-colors"),
        (Page::Start, "test-start-page"),
        (Page::Preview, "test-preview-page"),
    ] {
        p.visit(&bar, page, false);
        p.panel.snapshot(&format!("target/shots/{name}.png"));
    }
    p.visit(&bar, Page::Taskbar, false);
    p.scroll_by(&bar, 482.);
    p.panel.snapshot("target/shots/taskbar-area.png");
    p.scroll_by(&bar, -500.);
    p.perform(&mut bar, Target::Item(7));
    assert!(p.dropdown.is_some());
    p.panel.snapshot("target/shots/test-combo.png");
    p.input(&mut bar, Input::Key(53));
    assert!(p.dropdown.is_none() && p.shown);
    exercise(&mut p, &mut bar);
    p.close();
    println!("Verified Settings pages, notification rows, scrolling and dropdown dismissal");
}

fn click(p: &mut Preferences, bar: &mut Bar, t: Target) {
    let (_, a) = p
        .targets
        .iter()
        .find(|(v, _)| *v == t)
        .unwrap_or_else(|| panic!("missing {t:?} in {:?}", p.page));
    let (x, y) = (a.x + a.w / 2., a.y + a.h / 2.);
    assert_eq!(p.hit(x, y), Some(t));
    p.input(bar, Input::Move(x, y));
    for k in [Pointer::Down, Pointer::Up] {
        p.input(bar, Input::Mouse(x, y, k));
    }
}
fn exercise(p: &mut Preferences, bar: &mut Bar) {
    use Target::*;
    let before = bar.config.clone();
    p.visit(bar, super::Page::Taskbar, false);
    click(p, bar, Item(0));
    assert_ne!(before.locked, bar.config.locked);
    click(p, bar, Item(0));
    assert_eq!(before, bar.config);
    for q in ["時計", "音量", "Bluetooth", "システムトレー", "ログイン"] {
        p.panel.test_filter(q);
        p.input(bar, Input::Text);
        if q == "時計" {
            p.panel.snapshot("target/shots/search-settings.png");
        }
        assert!(p.rows.iter().any(Row::active), "{q}");
        assert!(
            !p.rows
                .iter()
                .any(|r| q == "時計" && r.title == "ネットワークの設定を開く")
        );
        p.input(bar, Input::FieldKey(36));
        assert!(p.focus.is_some());
        assert_eq!(before, bar.config);
        p.input(bar, Input::Key(53));
    }
    p.visit(bar, super::Page::Keys, false);
    click(p, bar, Item(0));
    p.input(bar, Input::Key(125));
    p.input(bar, Input::Search);
    assert!(p.dropdown.is_none());
    p.input(bar, Input::FieldKey(36));
    assert_eq!(before, bar.config);
    p.visit(bar, super::Page::Taskbar, false);
    p.panel.set(r(0., 0., 600., 460.));
    p.input(bar, Input::Resize);
    click(p, bar, Side);
    for k in [Pointer::Down, Pointer::Up] {
        p.input(bar, Input::Mouse(45., 145., k));
    }
    assert_eq!(bar.config, before);
    assert!(!p.targets.iter().any(|(t, _)| matches!(t, Item(_))));
    p.input(bar, Input::Key(48));
    assert_eq!(p.focus, Some(Page(super::Page::Home)));
    p.input(bar, Input::Key(53));
    assert!(!p.compact_open);
    p.input(bar, Input::FieldKey(48));
    assert_eq!(p.focus, Some(Item(0)));
    p.input(bar, Input::Key(119));
    p.input(bar, Input::Key(49));
    assert_eq!(bar.config, before);
    assert_eq!(p.scroll, p.max_scroll);
    p.input(bar, Input::Key(115));
    assert_eq!(p.scroll, 0.);
    p.visit(bar, super::Page::Icons, false);
    click(p, bar, Back);
    assert_eq!(p.page, super::Page::Area);
    assert!(p.shown);
    p.panel.set(r(0., 0., 1000., 760.));
    p.visit(bar, super::Page::Icons, false);
    let tray = bar.config.tray.clone();
    let first = p
        .rows
        .iter()
        .position(|r| matches!(r.kind, Kind::Indicator { index: Some(0), .. }))
        .unwrap();
    click(p, bar, Item(first));
    assert_ne!(tray[0].visible, bar.config.tray[0].visible);
    click(p, bar, Item(first));
    click(p, bar, Down(0));
    assert_eq!(bar.config.tray[0], tray[1]);
    click(p, bar, Up(1));
    assert_eq!(bar.config, before);
    click(p, bar, Item(0));
    assert!(bar.config.tray_all);
    assert!(!p.targets.iter().any(|(t, _)| *t == Item(first)));
    click(p, bar, Item(0));
    p.visit(bar, super::Page::System, false);
    let clock = p
        .rows
        .iter()
        .position(|r| {
            matches!(
                r.kind,
                Kind::Indicator {
                    icon: Source::Clock,
                    ..
                }
            )
        })
        .unwrap();
    click(p, bar, Item(clock));
    assert!(
        !bar.cells
            .iter()
            .any(|(t, _)| *t == tenbar::layout::Item::Clock)
    );
    click(p, bar, Item(clock));
    assert_eq!(bar.config, before);
    for (w, h) in [
        (540., 400.),
        (625., 422.),
        (726., 554.),
        (1000., 760.),
        (1280., 900.),
    ] {
        p.panel.set(r(0., 0., w, h));
        for page in super::Page::SIDE.into_iter().chain([
            super::Page::Home,
            super::Page::Icons,
            super::Page::System,
            super::Page::Extras,
        ]) {
            p.visit(bar, page, false);
            for end in [false, true] {
                if end {
                    p.input(bar, Input::Key(119));
                }
                for (t, a) in &p.targets {
                    assert!(
                        a.x >= 0.
                            && a.y >= 0.
                            && a.w > 0.
                            && a.h > 0.
                            && a.x + a.w <= w
                            && a.y + a.h <= h,
                        "{page:?} {w}x{h} {t:?} {a:?}"
                    );
                }
            }
        }
    }
}
