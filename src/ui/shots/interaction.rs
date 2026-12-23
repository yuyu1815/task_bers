use super::*;
pub(super) fn in_bounds(bar: &Bar) {
    let f = bar.pop.frame;
    for (i, (hit, a)) in bar.hits.iter().enumerate() {
        assert!(
            a.x >= 0. && a.y >= 0. && a.x + a.w <= f.w + 0.001 && a.y + a.h <= f.h + 0.001,
            "{hit:?} at {a:?}, panel {f:?}"
        );
        if bar.fly == Fly::Sound {
            assert!(a.w > 0. && a.h > 0.);
            for (other, b) in &bar.hits[..i] {
                assert!(
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y,
                    "overlapping audio controls: {hit:?} {a:?}, {other:?} {b:?}"
                );
            }
        }
    }
}
pub(super) fn run(time: Date) {
    let mut b = Bar::new(PathBuf::new(), true);
    b.time = time;
    b.catalog.retain(|a| {
        a.path.starts_with("/System/Applications/") || a.path == "/Applications/Safari.app"
    });
    for (w, h) in [(400., 320.), (480., 440.), (540., 496.), (1024., 800.)] {
        b.screen = r(0., 0., w, h);
        b.layout();
        for (fly, anchor) in [
            (Fly::Calendar, Item::Clock),
            (Fly::Actions, Item::Actions),
            (Fly::Search, Item::Search),
            (Fly::Sound, Item::Sound),
            (Fly::Network, Item::Network),
            (Fly::Control, Item::Clock),
            (Fly::Battery, Item::Clock),
        ] {
            b.open(fly, anchor, false);
            in_bounds(&b);
            if fly == Fly::Calendar {
                assert_eq!(
                    b.hits
                        .iter()
                        .filter(|(t, _)| matches!(t, Hit::PickDate(..)))
                        .count(),
                    42
                );
                b.action(Hit::ZoomOut, false);
                in_bounds(&b);
                b.action(Hit::ZoomOut, false);
                in_bounds(&b);
            }
            if fly == Fly::Actions {
                b.keyboard(48);
                assert!(b.panel_focus.is_some());
                b.keyboard(tenbar::launcher::BACK_TAB);
                assert_eq!(b.panel_focus, b.hits.last().map(|a| a.0.clone()));
            }
            if fly == Fly::Sound {
                b.sound = Some((0.5, false));
                b.keyboard(124);
                assert_eq!(b.sound, Some((0.52, false)));
                b.keyboard(49);
                assert_eq!(b.sound, Some((0.52, true)));
            }
            if w == 400. {
                b.pop
                    .snapshot(&format!("target/shots/test-compact-{fly:?}.png"));
            }
            b.dismiss();
        }
    }
    b.open(Fly::Sound, Item::Sound, false);
    let old = b.sound;
    b.keyboard(48);
    assert_eq!(b.panel_focus, Some(Hit::Outputs));
    b.keyboard(36);
    assert_eq!(b.fly, Fly::Jump);
    assert_eq!(
        b.menu_commands
            .iter()
            .filter(|c| matches!(c, Command::Output(_)))
            .count(),
        2
    );
    b.pop.snapshot("target/shots/outputs.png");
    b.keyboard(125);
    b.keyboard(125);
    b.keyboard(36);
    assert_eq!(b.sound, old);
    b.dismiss();
    b.screen = r(0., 0., 1440., 850.);
    let mut first = b.apps[0].clone();
    first.pid = 100;
    b.running = vec![first; 16];
    b.layout();
    b.open(Fly::View, Item::View, false);
    b.selected = 10;
    b.keyboard(125);
    assert_eq!((b.selected, b.offset), (15, 5));
    b.keyboard(126);
    assert_eq!(b.selected, 10);
    b.keyboard(53);
    // Test pinned apps outside the indexed folders and an orphaned tile.
    b.running.clear();
    let orphan = "/TenBarFixture/Gone.app".to_string();
    b.config.tiles[0] = orphan.clone();
    b.config.pins.push("/TenBarFixture/DemoOutside.app".into());
    b.layout();
    b.start();
    b.letter('A');
    b.keyboard(124);
    assert!(b.launcher.alphabet);
    b.keyboard(36);
    assert!(b.fly == Fly::Start && !b.launcher.alphabet);
    let cell = b
        .hits
        .iter()
        .find(|(t, _)| matches!(t, Hit::Tile(0, _)))
        .unwrap()
        .1;
    b.pop_mouse(cell.x + 12., cell.y + 20., Pointer::Right, 0);
    assert!(
        b.menu_commands
            .iter()
            .any(|c| matches!(c,Command::Pin(path,true) if path==&orphan))
    );
    b.dismiss();
    b.search();
    b.type_search("ｄｅｍｏｏｕｔｓｉｄｅ".into());
    assert!(
        b.hits
            .iter()
            .any(|(t, _)| matches!(t,Hit::Launch(s) if s.ends_with("DemoOutside.app")))
    );
    b.dismiss();
    use crate::preferences::{Input, Page};
    for (query, target) in [
        ("通知領域", Page::Area),
        ("システムトレー", Page::Area),
        ("メニューバー", Page::Extras),
        ("Ｗｉｎｄｏｗｓキー", Page::Keys),
        ("表示するアイコン", Page::Icons),
    ] {
        b.start();
        b.type_search(query.into());
        assert!(
            b.hits.iter().any(|(t, _)| *t == Hit::Preferences(target)),
            "{query}"
        );
        if target == Page::Icons {
            b.keyboard(36);
            assert!(b.indicator_settings_open());
            b.preferences_input(Input::Close);
        }
        b.dismiss();
    }
    b.handle(Event::TaskbarSettings);
    assert!(!b.preferences_open());
    b.navigate(false, false);
    b.handle(Event::TaskbarSettings);
    assert!(b.preferences_open());
    b.preferences_input(Input::Close);
    println!(
        "Verified compact panels, keyboard focus, kana search, external pins and missing tile recovery"
    );
}
