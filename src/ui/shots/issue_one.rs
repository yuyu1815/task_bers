//! Exercise the real popup handlers with only offscreen fixture content.
use super::*;

fn center(b: Rect) -> (f64, f64) {
    (b.x + b.w / 2., b.y + b.h / 2.)
}
fn target(b: &Bar, f: impl Fn(&Hit) -> bool) -> (f64, f64) {
    let (hit, rect) = b.hits.iter().find(|(hit, _)| f(hit)).expect("visible item");
    let at = center(*rect);
    assert_eq!(b.hit_at(at.0, at.1).as_ref(), Some(hit));
    at
}
fn click(b: &mut Bar, hit: Hit) {
    let (x, y) = target(b, |t| *t == hit);
    b.handle(Event::Mouse(true, x, y, Pointer::Down, 0));
    b.handle(Event::Mouse(true, x, y, Pointer::Up, 0));
}

fn edit(b: &mut Bar) {
    let pins = b.config.pins.clone();
    let tiles = b.config.tiles.clone();
    b.start();
    click(b, Hit::EditTiles);
    assert!(b.launcher.edit_tiles);
    click(b, Hit::TileTitle(0));
    assert_eq!(b.launcher.renaming, Some(0));
    b.pop.test_filter("作業道具");
    b.handle(Event::Text);
    assert_eq!(b.fly, Fly::Start);
    b.keyboard(36);
    assert_eq!(b.config.tile_title(0), "作業道具");
    click(b, Hit::TileTitle(0));
    b.pop.test_filter("キャンセル");
    b.keyboard(53);
    assert_eq!(b.config.tile_title(0), "作業道具");
    click(b, Hit::Tile(0, tiles[0].clone()));
    b.pop.snapshot("target/shots/tiles.png");
    click(b, Hit::Tile(2, tiles[2].clone()));
    assert_eq!(b.config.tiles[2], tiles[0]);
    let (x, y) = target(b, |t| matches!(t, Hit::Tile(2, _)));
    let (tx, ty) = target(b, |t| matches!(t, Hit::Tile(0, _)));
    b.pop_mouse(x, y, Pointer::Down, 0);
    b.pop_mouse(tx, ty, Pointer::Drag, 0);
    b.pop_mouse(tx, ty, Pointer::Up, 0);
    assert_eq!(b.config.tiles, tiles);
    assert!(b.launcher.edit_tiles);
    click(b, Hit::RemoveTile(4));
    let item = b
        .hits
        .iter()
        .find(|(t, _)| matches!(t,Hit::Index(_, p) if p == &tiles[4]))
        .unwrap()
        .0
        .clone();
    click(b, item);
    assert_eq!(b.config.tiles.last(), Some(&tiles[4]));
    assert_eq!(b.config.pins, pins);
    b.pop_mouse(tx, ty, Pointer::Right, 0);
    assert_eq!(b.fly, Fly::Jump);
    let tag = b
        .menu_commands
        .iter()
        .position(|c| matches!(c, Command::Pin(_, true)))
        .unwrap();
    let row = b.menu.test_row(tag);
    click(b, Hit::Menu(row));
    assert_eq!(b.fly, Fly::Start);
    assert!(b.launcher.edit_tiles);
    assert!(!b.config.tiles.contains(&tiles[0]));
    while !b.config.tiles.is_empty() {
        click(b, Hit::RemoveTile(0));
    }
    assert!(b.hits.iter().any(|(h, _)| *h == Hit::EditTiles));
    let first = b
        .hits
        .iter()
        .find(|(hit, _)| matches!(hit, Hit::Index(..)))
        .unwrap()
        .0
        .clone();
    let (x, y) = target(b, |h| *h == first);
    let blank = tenbar::launcher::GRID + 165.;
    for _ in 0..2 {
        b.pop_mouse(x, y, Pointer::Down, 0);
        b.pop_mouse(blank, 110., Pointer::Drag, 0);
        assert_eq!(b.launcher.drag_target, Some(b.config.tiles.len()));
        b.pop_mouse(blank, 110., Pointer::Up, 0);
        assert_eq!(b.config.tiles.len(), 1);
    }
    assert_eq!(b.config.pins, pins);
    b.keyboard(53);
    assert_eq!(b.fly, Fly::Start);
    assert!(!b.launcher.edit_tiles);
    click(b, Hit::Power);
    assert_eq!(b.fly, Fly::Start);
    for i in 0..3 {
        target(b, |hit| *hit == Hit::PowerChoice(i));
    }
    b.pop.snapshot("target/shots/power.png");
    b.keyboard(125);
    assert_eq!(b.launcher.power, Some(1));
    b.keyboard(53);
    assert_eq!(b.fly, Fly::Start);
    assert!(b.launcher.power.is_none());
    click(b, Hit::Power);
    click(b, Hit::Power);
    assert!(b.launcher.power.is_none());
    b.keyboard(53);
    assert_eq!(b.fly, Fly::None);
}

fn overlap(b: &mut Bar) {
    b.config = Config::default();
    let now = Instant::now();
    for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
        b.config.edge = edge;
        b.layout();
        b.covered = true;
        b.left = now - Duration::from_secs(2);
        let expanded = b.bar.frame;
        assert!(b.auto_hide(false, now) && b.hidden);
        assert!(!b.auto_hide(true, now) && b.hidden);
        b.bar_mouse(1., 1., Pointer::Right, 0);
        assert_eq!(b.fly, Fly::None);
        b.key(Key::Start);
        assert_eq!(b.fly, Fly::Start);
        assert!(!b.auto_hide(false, now) && !b.hidden);
        b.keyboard(53);
        assert!(b.auto_hide(true, now) && b.hidden);
        b.key(Key::Step(false));
        assert_eq!(b.fly, Fly::Navigate);
        b.keyboard(53);
        assert!(b.auto_hide(true, now) && b.hidden);
        b.covered = false;
        b.config.auto_hide = true;
        assert!(b.auto_hide(true, now) && !b.hidden);
        b.config.auto_hide = false;
        assert_eq!(b.bar.frame, expanded);
        let (x, y) = center(b.cell(Item::App(0)));
        let mut app = b.apps[0].clone();
        app.pid = 308;
        b.preview(0, vec![Card { app, window: None }], false);
        assert!(!b.auto_hide(false, now));
        b.bar_mouse(x, y, Pointer::Right, 0);
        assert_eq!(b.fly, Fly::Jump);
        let (px, py) = center(b.pop.frame);
        assert!(b.tracking_popup(px, py));
        assert!(!b.auto_hide(false, now));
        b.handle(Event::Outside);
        assert_eq!(b.fly, Fly::None);
        b.settings_menu();
        b.menu_key(125);
        b.menu_key(124);
        assert!(!b.auto_hide(false, now));
        b.keyboard(53);
        assert_eq!(b.fly, Fly::Jump);
        b.keyboard(53);
        assert_eq!(b.fly, Fly::None);
    }
}

pub(super) fn run(time: Date) {
    let mut b = Bar::new(PathBuf::new(), true);
    b.time = time;
    b.screen = r(0., 0., 1200., 800.);
    guide_catalog(&mut b);
    b.layout();
    b.pop.check_tile_editor();
    assert!(
        crate::QUEUE
            .take()
            .iter()
            .any(|e| matches!(e, Event::Input(36)))
    );
    edit(&mut b);
    b.preview(
        0,
        vec![Card {
            app: b.apps[0].clone(),
            window: None,
        }],
        false,
    );
    click(&mut b, Hit::PreviewSetup(0));
    assert_eq!(b.fly, Fly::None);
    assert!(b.preferences_open());
    b.preferences_input(crate::preferences::Input::Close);
    overlap(&mut b);
    panels(&mut b);
    pages(&mut b);
    short_panels(&mut b);
    search_shortcuts(&mut b);
    println!(
        "Verified network selection, mixer sliders, mute, reset, permission and error panels, and 19 variable previews on four edges at three resolutions"
    );
    println!(
        "Verified tile editing, power menu, covered keyboard access and normal auto-hide on four sides"
    );
}

fn panels(b: &mut Bar) {
    use crate::ui::{mixer::Action as Mix, wifi::Action as WiFi};
    for (w, h, light) in [(1200., 800., false), (400., 320., true)] {
        b.config = Config {
            light,
            ..Config::default()
        };
        b.covered = false;
        b.screen = r(0., 0., w, h);
        b.network = Network::Wifi;
        b.layout();
        b.quick_panel(Fly::Control);
        click(b, Hit::Panel(Fly::Network));
        assert_eq!(b.fly, Fly::Network);
        target(b, |t| *t == Hit::Wifi(WiFi::Disconnect(0)));
        click(b, Hit::Wifi(WiFi::Select(1)));
        target(b, |t| *t == Hit::Wifi(WiFi::Join));
        b.keyboard(125);
        assert_eq!(b.panel_focus, Some(Hit::Wifi(WiFi::Select(2))));
        b.keyboard(36);
        assert_eq!(b.panel_focus, Some(Hit::Wifi(WiFi::Join)));
        interaction::in_bounds(b);
        b.keyboard(53);

        b.quick_panel(Fly::Control);
        click(b, Hit::Panel(Fly::Sound));
        assert_eq!(b.fly, Fly::Sound);
        let master = b.sound;
        let source = b
            .hits
            .iter()
            .find_map(|(t, _)| match t {
                Hit::Mixer(Mix::Slider(s)) => Some(s.clone()),
                _ => None,
            })
            .unwrap();
        let slider = Hit::Mixer(Mix::Slider(source.clone()));
        let (x, y) = target(b, |t| *t == slider);
        b.pop_mouse(x, y, Pointer::Down, 0);
        b.pop_mouse(x - 60., y, Pointer::Drag, 0);
        b.pop_mouse(x - 60., y, Pointer::Up, 0);
        assert_eq!(b.mixer.level(&source), Some(sound::Level::new(25)));
        click(b, Hit::Mixer(Mix::Mute(source.clone())));
        assert!(b.mixer.level(&source).unwrap().muted);
        b.panel_focus = Some(slider);
        b.keyboard(124);
        assert_eq!(b.mixer.level(&source), Some(sound::Level::new(27)));
        assert_eq!(master, b.sound);
        click(b, Hit::Mixer(Mix::Reset));
        assert_eq!(b.mixer.level(&source), Some(sound::Level::default()));
        assert!(!b.hits.iter().any(|(h, _)| *h == Hit::Mixer(Mix::Reset)));
        if !light {
            b.pop.snapshot("target/shots/mixer-start.png");
        }
        // The very first interaction can be mute, without a per-row check.
        click(b, Hit::Mixer(Mix::Mute(source.clone())));
        assert_eq!(
            b.mixer.level(&source),
            Some(sound::Level::new(100).toggled())
        );
        b.mixer_example(sound::Permission::Blocked);
        interaction::in_bounds(b);
        target(
            b,
            |h| matches!(h, Hit::Url(url) if url.ends_with("Privacy_ScreenCapture")),
        );
        b.pop.snapshot(if light {
            "target/shots/test-mixer-blocked-compact.png"
        } else {
            "target/shots/test-mixer-blocked.png"
        });
        click(b, Hit::Mixer(Mix::Recheck));
        b.pop.snapshot(if light {
            "target/shots/test-mixer-check-compact.png"
        } else {
            "target/shots/test-mixer-check.png"
        });
        interaction::in_bounds(b);
        b.keyboard(53);
    }
}

fn pages(b: &mut Bar) {
    for (w, h) in [(1200., 800.), (640., 480.), (400., 320.)] {
        b.screen = r(-w, 0., w, h);
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            b.config.edge = edge;
            b.layout();
            let cards = (1..=19)
                .map(|id| Card {
                    app: b.apps[0].clone(),
                    window: Some(Window {
                        id,
                        ax: None,
                        frame: if id % 2 == 0 {
                            r(0., 0., 640., 1230.)
                        } else {
                            r(0., 0., 1450., 810.)
                        },
                        minimized: false,
                        title: format!("テスト {id}"),
                    }),
                })
                .collect();
            b.preview(0, cards, false);
            let panel = b.pop.frame;
            let mut next = 0;
            loop {
                assert_eq!(next, b.offset);
                assert_eq!(panel, b.pop.frame);
                interaction::in_bounds(b);
                let count = b.card_count();
                assert!(count > 0);
                for i in next..next + count {
                    target(b, |t| *t == Hit::Card(i));
                    target(b, |t| *t == Hit::Close(i));
                }
                next += count;
                if next == b.cards.len() {
                    break;
                }
                click(b, Hit::Page(1));
            }
            for _ in 0..19 {
                b.keyboard(123);
                target(b, |t| *t == Hit::Card(b.selected));
            }
            b.keyboard(53);
        }
    }
}

fn short_panels(b: &mut Bar) {
    use crate::ui::wifi::Action as WiFi;
    b.config = Config {
        bar_rows: 4,
        ..Config::default()
    };
    b.battery = Some(Battery {
        percent: 100,
        charging: false,
        plugged: true,
        low_power: false,
        minutes: None,
    });
    tenbar::tray::power(&mut b.config.tray, true);
    b.network = Network::Wired;
    b.screen = r(0., 0., 400., 320.);
    b.layout();
    assert_eq!(b.bar.frame.h, 160.);
    for fly in [Fly::Battery, Fly::Control, Fly::Sound, Fly::Network] {
        b.quick_panel(fly);
        assert_eq!(b.pop.frame.h, 160.);
        interaction::in_bounds(b);
        b.pop
            .snapshot(&format!("target/shots/test-short-{fly:?}.png"));
        if fly == Fly::Sound {
            b.mixer_example(sound::Permission::Blocked);
            interaction::in_bounds(b);
            b.pop.snapshot("target/shots/test-mixer-blocked-short.png");
            click(b, Hit::Mixer(mixer::Action::Page(true)));
            interaction::in_bounds(b);
            click(b, Hit::Mixer(mixer::Action::Page(false)));
        }
        if fly == Fly::Network {
            target(b, |t| *t == Hit::Wifi(WiFi::Disconnect(0)));
            click(b, Hit::Wifi(WiFi::Page(1)));
            click(b, Hit::Wifi(WiFi::Select(1)));
            target(b, |t| *t == Hit::Wifi(WiFi::Join));
            interaction::in_bounds(b);
        }
        b.dismiss();
    }
    b.config.edge = tenbar::model::Edge::Right;
    b.config.vertical_width = 76;
    b.layout();
    b.quick_panel(Fly::Sound);
    assert_eq!(b.pop.frame.w, 324.);
    b.mixer_example(sound::Permission::Blocked);
    interaction::in_bounds(b);
    b.pop
        .snapshot("target/shots/test-mixer-blocked-vertical.png");
    b.mixer_example(sound::Permission::Allowed);
    b.mixer_error_example(false);
    interaction::in_bounds(b);
    b.pop.snapshot("target/shots/test-mixer-route-error.png");
    b.mixer_error_example(true);
    interaction::in_bounds(b);
    target(b, |t| *t == Hit::Outputs);
    target(b, |t| *t == Hit::Volume);
    assert!(!b.hits.iter().any(|(h, _)| matches!(h, Hit::Mixer(_))));
    b.pop.snapshot("target/shots/test-mixer-unsupported.png");
    b.dismiss();
}

fn search_shortcuts(b: &mut Bar) {
    // A hidden tray entry should not make its panel unreachable.
    b.screen = r(0., 0., 1200., 800.);
    b.config = Config::default();
    for item in &mut b.config.tray {
        item.enabled = false;
    }
    b.layout();
    for (query, action, expected) in [
        (
            "コントロールセンター",
            Hit::Panel(Fly::Control),
            Fly::Control,
        ),
        ("音量ミキサー", Hit::Panel(Fly::Sound), Fly::Sound),
        ("Wi-Fi", Hit::Panel(Fly::Network), Fly::Network),
        ("バッテリー", Hit::Panel(Fly::Battery), Fly::Battery),
        ("タイルを編集", Hit::EditTiles, Fly::Start),
        ("再起動", Hit::Power, Fly::Jump),
    ] {
        b.start();
        b.type_search(query.to_owned());
        assert!(b.hits.iter().any(|(h, _)| *h == action), "{query}");
        b.keyboard(36);
        assert_eq!(b.fly, expected, "{query}");
        if action == Hit::EditTiles {
            assert!(b.launcher.edit_tiles);
        }
        b.dismiss();
    }
}
