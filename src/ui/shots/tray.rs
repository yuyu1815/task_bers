//! Exercise the real pointer and keyboard routes with a fixed fixture.
//! No live status items, external applications, or grants are involved.
use super::*;
use tenbar::tray::{self, Source};
fn center(rect: Rect) -> (f64, f64) {
    (rect.x + rect.w / 2., rect.y + rect.h / 2.)
}
fn drag(bar: &mut Bar, from: Item, to: Item) {
    let (x, y) = center(bar.cell(from));
    let (tx, ty) = center(bar.cell(to));
    bar.bar_mouse(x, y, Pointer::Down, 0);
    bar.bar_mouse(tx, ty, Pointer::Drag, 0);
    bar.bar_mouse(tx, ty, Pointer::Up, 0);
}
fn pull_out(bar: &mut Bar, source: &Source, to: Item) {
    bar.open(Fly::Tray, Item::Tray, false);
    let i = bar
        .config
        .tray
        .iter()
        .position(|e| &e.source == source)
        .unwrap();
    let (x, y) = center(
        bar.hits
            .iter()
            .find(|(h, _)| *h == Hit::Indicator(i))
            .unwrap()
            .1,
    );
    let (bx, by) = center(bar.cell(to));
    let p = bar.pop.frame;
    let b = bar.bar.frame;
    let (tx, ty) = (bx + b.x - p.x, by + p.y + p.h - b.y - b.h);
    bar.pop_mouse(x, y, Pointer::Down, 0);
    bar.pop_mouse(tx, ty, Pointer::Drag, 0);
    bar.pop_mouse(tx, ty, Pointer::Up, 0);
    assert_eq!(bar.fly, Fly::None);
    let i = bar
        .config
        .tray
        .iter()
        .position(|e| &e.source == source)
        .unwrap();
    assert!(bar.config.tray[i].visible);
    assert!(bar.cells.iter().any(|(item, _)| *item == source.item(i)));
}
fn fixture(time: Date) -> Bar {
    let mut b = Bar::new(PathBuf::new(), true);
    b.catalog.retain(|a| {
        a.path.starts_with("/System/Applications/") || a.path == "/Applications/Safari.app"
    });
    b.time = time;
    b.screen = r(0., 0., 1200., 800.);
    b.layout();
    b
}
pub(super) fn run(time: Date) {
    for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
        let mut b = fixture(time);
        b.config.edge = edge;
        b.layout();
        let pins = b.config.pins.clone();
        let app = Source::App(pins[1].clone());
        drag(&mut b, Item::App(1), Item::Tray);
        assert_eq!(b.config.pins, pins);
        assert_eq!(
            b.config
                .tray
                .iter()
                .filter(|e| e.source == app && !e.visible)
                .count(),
            1
        );
        drag(&mut b, Item::App(1), Item::Tray);
        assert_eq!(b.config.tray.iter().filter(|e| e.source == app).count(), 1);
        pull_out(&mut b, &app, Item::Network);
        let i = b.config.tray.iter().position(|e| e.source == app).unwrap();
        drag(&mut b, Item::Extra(i), Item::Tray);
        assert!(!b.config.tray[i].visible);
        drag(&mut b, Item::Sound, Item::Tray);
        b.open(Fly::Sound, Item::Sound, false);
        assert_eq!(b.cell(Item::Sound), b.cell(Item::Tray));
        b.dismiss();
        pull_out(&mut b, &Source::Sound, Item::Language);
        assert_eq!(b.config.pins, pins);
        b.command(Command::RemoveIndicator(i));
        assert!(!b.config.tray.iter().any(|e| e.source == app));
    }
    let mut b = fixture(time);
    b.key(Key::Tray);
    b.keyboard(36);
    assert_eq!(b.fly, Fly::Tray);
    b.keyboard(124);
    assert_eq!(b.selected, 1);
    b.keyboard(53);
    assert_eq!(b.anchor, Some(Item::Tray));
    b.keyboard(36);
    b.keyboard(36);
    assert!(b.preferences_open());
    b.preferences_input(crate::preferences::Input::Close);
    b.config.tray_all = true;
    b.layout();
    assert!(!b.cells.iter().any(|(t, _)| *t == Item::Tray));
    b.bar.snapshot("target/shots/test-tray-all.png");
    b.config.tray_all = false;
    for i in 0..40 {
        tray::insert(
            &mut b.config,
            Source::App(format!("/Fixture{i}.app")),
            false,
        );
    }
    b.layout();
    b.key(Key::Tray);
    b.keyboard(36);
    b.pop_mouse(12., 12., Pointer::Wheel(-1.), 0);
    assert_eq!(b.offset, 6);
    assert!(b.selected >= b.offset);
    b.keyboard(119);
    assert_eq!(b.selected, 41);
    b.keyboard(109);
    assert!(
        b.menu_commands
            .iter()
            .any(|c| matches!(c, Command::Notify(_, true)))
    );
    b.dismiss();
    guide(time);
    println!("Verified chevron focus, 42 items, and drags in both directions on all four edges");
}
fn guide(time: Date) {
    let mut b = fixture(time);
    let app = Source::App(b.config.pins[1].clone());
    let width = b.cell(Item::App(1)).w;
    let mail = b.cell(Item::App(1)).x;
    let chevron = b.cell(Item::Tray);
    let before = b.bar.illustration();
    drag(&mut b, Item::App(1), Item::Tray);
    b.screen = r(0., 0., 1200., 800.);
    b.layout();
    b.open(Fly::Tray, Item::Tray, false);
    let i = b.config.tray.iter().position(|e| e.source == app).unwrap();
    let place = b
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::Indicator(i))
        .unwrap()
        .1;
    b.hot = Some(Hit::Indicator(i));
    b.draw_popup();
    b.pop.snapshot("target/shots/tray-filled.png");
    let popup = b.pop.illustration();
    b.indicator_menu(i, false);
    b.pop.snapshot("target/shots/tray-menu.png");
    b.dismiss();
    pull_out(&mut b, &app, Item::Network);
    b.screen = r(0., 0., 1200., 800.);
    b.layout();
    let after = b.bar.illustration();
    let right = b.cell(Item::Tray).x;
    let entry = b.config.tray.iter().position(|e| e.source == app).unwrap();
    let icon = b.cell(Item::Extra(entry));
    let mut frame = Panel::new(true);
    let mut s = Scene::default();
    let page = r(0., 0., 1000., 332.);
    let (blue, ink, gold) = (0x006abb, 0x183552, 0xffc845);
    s.fill(page, 0xf1f6fb);
    for (x, n, label) in [
        (24., "1", "アプリを ∧ へ"),
        (352., "2", "∧ を開く"),
        (642., "3", "時計の横へドラッグ"),
    ] {
        s.fill(r(x, 26., 32., 32.), blue);
        s.center(r(x, 26., 32., 32.), n, WHITE, 18.);
        s.heading(r(x + 45., 21., 285., 40.), label, ink, 22.);
    }
    for x in [330., 620.] {
        s.fill(r(x, 24., 1., 209.), 0xcbdce9);
    }
    s.detail(45., 119., r(mail, 0., width, 40.), before.clone());
    s.detail(225., 119., r(chevron.x, 0., chevron.w * 2., 40.), before);
    s.border(r(45., 119., width, 40.), gold, 2.);
    s.border(r(225., 119., 24., 40.), gold, 2.);
    s.center(r(98., 100., 118., 72.), "⟶", blue, 43.);
    s.image(r(433., 99., 80., 80.), popup);
    s.border(r(433. + place.x, 99. + place.y, place.w, place.h), gold, 2.);
    s.detail(690., 119., r(right, 0., 1200. - right, 40.), after);
    s.border(r(690. + icon.x - right, 119., icon.w, 40.), gold, 2.);
    for (x, w, label) in [
        (16., 302., "左のピンはそのまま残ります"),
        (342., 260., "メールが中に入りました"),
        (634., 345., "右クリックでも移動できます"),
    ] {
        s.center(r(x, 188., w, 32.), label, ink, 16.);
    }
    s.fill(r(0., 252., 1000., 80.), 0x173955);
    s.center(
        r(0., 252., 1000., 80.),
        "元に戻すときは、時計の横のアイコンを ∧ へドラッグします。",
        WHITE,
        20.,
    );
    frame.set(page);
    frame.update(s);
    frame.snapshot("target/shots/tray-flow.png");
}
