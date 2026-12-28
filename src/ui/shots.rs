//! All images in the offline guide use native TenBar views and a fixed
//! catalog of system apps. Never use live windows or user documents here.
mod guide;
mod interaction;
mod issue_one;
mod tray;
use super::*;
use crate::paint::{Scene, WHITE};

// The headless guide may have no connection to the workspace icon service.
// Use the fixture applications' own resources for repeatable, visible buttons.
pub(super) fn system_icon(path: &str) -> Option<Id> {
    use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};
    use objc2_foundation::{NSBundle, NSString};
    if !path.starts_with("/System/Applications/") && path != "/Applications/Safari.app" {
        return None;
    }
    let app = NSBundle::bundleWithPath(&mac::ns(path))?;
    let icon = app
        .objectForInfoDictionaryKey(&mac::ns("CFBundleIconFile"))?
        .downcast::<NSString>()
        .ok()?
        .to_string();
    let file = format!(
        "{path}/Contents/Resources/{}.icns",
        icon.trim_end_matches(".icns")
    );
    unsafe {
        let raw: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![raw, initWithContentsOfFile:&*mac::ns(&file)]
    }
}

// On a headless Mac displayNameAtPath: can return the raw English file
// name. Keep the Japanese launcher labels in the illustrated quick guide.
fn guide_catalog(bar: &mut Bar) {
    use objc2::{class, msg_send};
    bar.catalog.retain(|a| {
        a.path.starts_with("/System/Applications/") || a.path == "/Applications/Safari.app"
    });
    for app in &mut bar.catalog {
        let path = format!("{}/Contents/Resources/InfoPlist.loctable", app.path);
        let table: Option<Id> = unsafe {
            msg_send![class!(NSDictionary), dictionaryWithContentsOfFile:&*mac::ns(&path)]
        };
        if let Some(ja) = table.and_then(|t| mac::get(&t, "ja"))
            && let Some(name) =
                mac::get(&ja, "CFBundleDisplayName").or_else(|| mac::get(&ja, "CFBundleName"))
        {
            app.name = mac::string(&name);
        }
    }
    bar.catalog.sort_by_cached_key(|a| a.name.to_lowercase());
}

pub fn snapshots() {
    keys::check_single_key();
    let mut bar = Bar::new(PathBuf::new(), true);
    std::fs::create_dir_all("target/shots").unwrap();
    bar.screen = r(0., 0., 1200., 800.);
    for (i, app) in bar.apps.iter_mut().enumerate() {
        app.pid = if i == 0 || i == 2 { 100 + i as i32 } else { 0 }
    }
    guide_catalog(&mut bar);
    bar.active = 100;
    bar.window_counts.insert(100, 3);
    bar.running = bar.apps.iter().filter(|a| a.running()).cloned().collect();
    bar.time = Date {
        year: 2026,
        month: 12,
        day: 13,
        hour: 14,
        minute: 30,
        second: 0,
    };
    bar.layout();
    bar.note_active(102);
    bar.note_active(100);
    bar.bar.snapshot("target/shots/bar.png");
    let mut slots = bar
        .cells
        .iter()
        .map(|(_, b)| (b.x as i32, b.w as i32))
        .collect::<Vec<_>>();
    slots.sort();
    std::fs::write(
        "target/shots/buttons.json",
        serde_json::to_vec(&slots).unwrap(),
    )
    .unwrap();
    let mut tray = Panel::new(true);
    let mut scene = Scene::default();
    let tray_x = bar.cell(Item::Tray).x;
    let tray_w = bar.bar.frame.w - tray_x;
    scene.detail(0., 0., r(tray_x, 0., tray_w, 40.), bar.bar.illustration());
    tray.set(r(0., 0., tray_w, 40.));
    tray.update(scene);
    tray.snapshot("target/shots/right.png");
    bar.key(Key::Step(false));
    assert_eq!(bar.anchor, Some(Item::App(0)));
    bar.keyboard(124);
    assert_eq!(bar.anchor, Some(Item::App(1)));
    bar.bar.snapshot("target/shots/keyboard.png");
    bar.key(Key::Tray);
    assert_eq!(bar.anchor, Some(Item::Tray));
    bar.keyboard(53);
    assert_eq!(bar.fly, Fly::None);
    for (key, fly) in [
        (Key::Start, Fly::Start),
        (Key::View, Fly::View),
        (Key::Calendar, Fly::Calendar),
    ] {
        bar.key(key);
        assert_eq!(bar.fly, fly);
        bar.key(key);
        assert_eq!(bar.fly, Fly::None);
    }
    let mut examples = None;
    for (name, fly, item) in [
        ("start", Fly::Start, Item::Start),
        ("discover", Fly::Search, Item::Search),
        ("actions", Fly::Actions, Item::Actions),
        ("calendar", Fly::Calendar, Item::Clock),
        ("view", Fly::View, Item::View),
        ("tray", Fly::Tray, Item::Tray),
        ("sound", Fly::Sound, Item::Sound),
    ] {
        bar.dismiss();
        bar.open(fly, item, false);
        bar.pop.snapshot(&format!("target/shots/{name}.png"));
        if fly == Fly::Sound {
            let count = |slider| {
                bar.hits
                    .iter()
                    .filter(|(h, _)| match h {
                        Hit::Mixer(mixer::Action::Slider(_)) => slider,
                        Hit::Mixer(mixer::Action::Mute(_)) => !slider,
                        _ => false,
                    })
                    .count()
            };
            assert_eq!((count(true), count(false)), (4, 4));
            interaction::in_bounds(&bar);
        }
        if fly == Fly::Calendar {
            bar.action(Hit::PickDate(2026, 12, 15), false);
            bar.pop.snapshot("target/shots/selected.png");
            bar.action(Hit::ZoomOut, false);
            bar.pop.snapshot("target/shots/months.png");
            bar.action(Hit::ZoomOut, false);
            bar.pop.snapshot("target/shots/years.png");
        }
        if fly == Fly::Actions {
            permission_guide(tray.illustration(), tray_w, bar.pop.illustration());
            bar.action(Hit::Toggle(OptionKey::Expand), false);
            bar.pop.snapshot("target/shots/collapsed.png");
            bar.action(Hit::Toggle(OptionKey::Expand), false);
        }
        if fly == Fly::Start {
            let start = bar.pop.illustration();
            let idle_bar = bar.bar.illustration();
            let n = bar.launch_length();
            bar.action(Hit::Fold, false);
            assert_eq!(bar.launch_length(), n + 1);
            bar.action(Hit::Fold, false);
            assert_eq!(bar.launch_length(), n);
            bar.action(Hit::Rail, false);
            bar.pop.snapshot("target/shots/rail.png");
            bar.action(Hit::Rail, false);
            bar.letter('A');
            bar.pop.snapshot("target/shots/alphabet.png");
            bar.letter('C');
            bar.type_search("電卓".into());
            assert_eq!(bar.fly, Fly::Search);
            let search = bar.pop.illustration();
            let input = bar.bar.illustration();
            examples = Some(guide_panels(start, idle_bar, search, input));
        }
    }
    bar.preview(
        0,
        vec![Card {
            app: bar.apps[0].clone(),
            window: None,
        }],
        false,
    );
    bar.pop.snapshot("target/shots/preview.png");
    window_examples(&mut bar, examples.unwrap());
    bar.check_group_commands();
    bar.check_browser_menu();
    bar.app_menu(bar.apps[0].clone(), None);
    bar.pop.snapshot("target/shots/jump.png");
    control_examples(&mut bar);
    bar.network = Network::Wifi;
    bar.network_menu();
    bar.pop.snapshot("target/shots/network.png");
    bar.network = Network::Connected;
    bar.start_menu();
    bar.pop.snapshot("target/shots/winx.png");
    bar.settings_menu();
    bar.pop.snapshot("target/shots/settings.png");
    bar.menu_key(125);
    bar.menu_key(124);
    bar.menu.snapshot_child("target/shots/search-menu.png");
    bar.dismiss();
    bar.config.edge = Edge::Left;
    bar.config.light = true;
    bar.layout();
    bar.bar.snapshot("target/shots/left.png");
    bar.config.edge = Edge::Bottom;
    bar.config.light = false;
    bar.screen.w = 1000.;
    bar.layout();
    let scene = bar.guide_scene();
    bar.pop.set(r(0., 0., 1000., 182.));
    bar.pop.update(scene);
    bar.pop.snapshot("target/shots/map.png");
    panel_checks(&mut bar);
    resize_checks(bar.time);
    start_resize_checks(&mut bar);
    interaction::run(bar.time);
    issue_one::run(bar.time);
    tray::run(bar.time);
    for q in ["はじめの設定", "初期設定", "権限", "許可", "Dock", "setup"] {
        bar.dismiss();
        bar.start();
        bar.type_search(q.into());
        assert!(
            bar.hits
                .iter()
                .any(|(hit, _)| *hit == Hit::Preferences(crate::preferences::Page::Setup)),
            "{q}"
        );
        if matches!(q, "はじめの設定" | "初期設定") {
            bar.keyboard(36);
            assert!(bar.setup_open());
            bar.preferences_input(crate::preferences::Input::Close);
        }
        bar.dismiss();
    }
    crate::preferences::checks::run(bar.time);
    guide::render(&mut bar);
}

fn control_examples(b: &mut Bar) {
    use tenbar::tray::{self, Source};
    b.dismiss();
    b.battery = Some(Battery {
        percent: 59,
        charging: false,
        plugged: false,
        low_power: true,
        minutes: Some(191),
    });
    tray::power(&mut b.config.tray, true);
    b.network = Network::Wired;
    b.layout();
    let click = |b: &mut Bar, source| {
        let i = b
            .config
            .tray
            .iter()
            .position(|e| e.source == source)
            .unwrap();
        let item = source.item(i);
        let rect = b.cell(item);
        let (x, y) = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
        b.bar_mouse(x, y, Pointer::Down, 0);
        b.bar_mouse(x, y, Pointer::Up, 0);
    };
    click(b, Source::Power);
    assert_eq!(b.fly, Fly::Battery);
    b.pop.snapshot("target/shots/battery.png");
    click(b, Source::Power);
    assert_eq!(b.fly, Fly::None);
    click(b, Source::Control);
    assert_eq!(b.fly, Fly::Control);
    b.pop.snapshot("target/shots/control.png");
    let start = b.cell(Item::Tray).x;
    let mut strip = Panel::new(true);
    let mut s = Scene::default();
    let w = b.bar.frame.w - start;
    s.detail(0., 0., r(start, 0., w, 40.), b.bar.illustration());
    strip.set(r(0., 0., w, 40.));
    strip.update(s);
    strip.snapshot("target/shots/wired.png");
    for hit in [Hit::Brightness, Hit::Volume] {
        let rect = b.hits.iter().find(|(t, _)| *t == hit).unwrap().1;
        for kind in [Pointer::Down, Pointer::Drag, Pointer::Up] {
            b.pop_mouse(rect.x + rect.w * 0.25, rect.y + rect.h / 2., kind, 0);
        }
        b.panel_focus = Some(hit);
        b.keyboard(124);
    }
    assert_eq!(b.brightness.unwrap().value, 0.27);
    assert_eq!(b.sound.unwrap().0, 0.27);
    b.action(Hit::Panel(Fly::Battery), false);
    assert_eq!(b.fly, Fly::Battery);
    b.dismiss();
    b.battery = None;
    tray::power(&mut b.config.tray, false);
    b.sound = Some((0.64, false));
    b.layout();
    println!(
        "Verified tray to battery and control center, display and sound sliders, and gear toggle"
    );
}

/// Use the real tray and permission row. The remaining instructions refer to
/// System Settings, where the user must make the choice on their own Mac.
fn permission_guide(tray: Id, tray_w: f64, actions: Id) {
    let mut frame = Panel::new(true);
    let mut s = Scene::default();
    let page = r(0., 0., 1000., 342.);
    let blue = 0x006cbb;
    let ink = 0x102a42;
    let dim = 0x37536a;
    let yellow = 0xffc845;
    s.fill(page, 0xf1f6fb);
    s.fill(r(486., 27., 1., 219.), 0xcbdce9);
    for (x, y, n, title) in [
        (30., 28., "1", "右端の吹き出しを押す"),
        (30., 145., "2", "「Windows キー」を押す"),
        (523., 28., "3", "案内で「続ける」を押す"),
    ] {
        s.fill(r(x, y, 32., 32.), blue);
        s.center(r(x, y, 32., 32.), n, WHITE, 19.);
        s.heading(r(x + 48., y - 3., 392., 38.), title, ink, 22.);
    }
    s.image(r(78., 76., tray_w, 40.), tray);
    s.border(r(78. + tray_w - 47., 76., 40., 40.), yellow, 3.);
    s.detail(78., 191., r(16., 93., 364., 63.), actions);
    s.border(r(78., 191., 364., 63.), yellow, 3.);
    s.heading(
        r(571., 70., 398., 50.),
        "入力監視で TenBar をオン",
        blue,
        25.,
    );
    s.text(
        r(571., 136., 400., 32.),
        "再起動を求められたら TenBar を開き直します。",
        dim,
        17.,
    );
    s.text(
        r(571., 170., 400., 32.),
        "一覧にない場合は「＋」から追加します。",
        dim,
        17.,
    );
    s.text(
        r(571., 211., 400., 32.),
        "アプリケーション → TenBar.app",
        ink,
        17.,
    );
    s.fill(r(0., 280., 1000., 62.), 0x173955);
    s.glyph("start", r(34., 301., 20., 20.), WHITE);
    s.heading(
        r(78., 290., 409., 42.),
        "許可後　　⌘ を押して離す",
        WHITE,
        21.,
    );
    s.heading(
        r(523., 290., 456., 42.),
        "許可前でも　　Ctrl ＋ Esc で開く",
        WHITE,
        21.,
    );
    frame.set(page);
    frame.update(s);
    frame.snapshot("target/shots/permission.png");
}

/// Off-screen AppKit integration, including animation selectors and reflow
/// of the native material when switching orientation or compact search.
fn panel_checks(bar: &mut Bar) {
    bar.dismiss();
    bar.bar.check_editor();
    assert!(!crate::QUEUE.take().is_empty());
    let added = mac::recently_added(&bar.catalog);
    assert!(added.is_empty()); // The demo catalog includes only system apps.
    let sample = [App::new(
        std::env::current_dir()
            .unwrap()
            .join("target/shots")
            .to_string_lossy()
            .to_string(),
        "TenBar".into(),
    )];
    assert!(mac::recently_added(&sample).iter().all(|i| *i == 0));
    for (n, (edge, light, enabled)) in [
        (Edge::Top, false, true),
        (Edge::Right, true, true),
        (Edge::Bottom, false, false),
        (Edge::Left, false, true),
    ]
    .into_iter()
    .enumerate()
    {
        bar.config.edge = edge;
        bar.config.light = light;
        bar.config.search = tenbar::model::Search::Icon;
        bar.bar.material(light, enabled);
        bar.pop.material(light, enabled);
        bar.layout();
        bar.bar.snapshot(&format!("target/shots/test-edge-{n}.png"));
        bar.start();
        assert_eq!(bar.fly, Fly::Start);
        use tenbar::launcher::{BACK_TAB, Focus};
        for (code, expected) in [
            (48, Focus::List),
            (48, Focus::Tile(0)),
            (125, Focus::Tile(3)),
            (124, Focus::Tile(4)),
            (48, Focus::Rail(0)),
            (126, Focus::Rail(5)),
            (BACK_TAB, Focus::Tile(0)),
            (123, Focus::List),
        ] {
            bar.keyboard(code);
            assert_eq!(bar.launcher.focus, expected);
        }
        bar.pop.animate(edge, 22.);
        bar.pop
            .snapshot(&format!("target/shots/test-start-{n}.png"));
        bar.type_search("電卓".into());
        assert_eq!(bar.fly, Fly::Search);
        bar.keyboard(BACK_TAB);
        assert!(bar.launcher.category == Category::Settings);
        bar.keyboard(48);
        assert!(bar.launcher.category == Category::All);
        assert!(
            bar.hits
                .iter()
                .any(|(hit, _)| matches!(hit,Hit::Launch(p) if p.ends_with("/Calculator.app")))
        );
        bar.pop
            .snapshot(&format!("target/shots/test-search-{n}.png"));
        bar.keyboard(53);
        assert_eq!(bar.fly, Fly::Start);
        bar.keyboard(53);
        assert_eq!(bar.fly, Fly::None);
        bar.settings_menu();
        bar.keyboard(125);
        bar.keyboard(124);
        bar.keyboard(53);
        assert_eq!(bar.fly, Fly::Jump);
        bar.keyboard(53);
        assert_eq!(bar.fly, Fly::None);
    }
    println!(
        "Verified all four edges, materials, menu hierarchy, focus order, search and escape paths"
    );
}

/// Use the exact rendered Start, search result and bar for a three-step
/// illustrated walkthrough. Keep the bottom row at its native 1:1 size.
fn guide_panels(start: Id, idle: Id, search: Id, input: Id) -> [Id; 2] {
    let mut frame = Panel::new(true);
    let mut s = Scene::default();
    s.image(r(0., 0., 818., 668.), search.clone());
    s.detail(0., 668., r(48., 0., 818., 40.), input.clone());
    frame.set(r(0., 0., 818., 708.));
    frame.update(s);
    frame.snapshot("target/shots/search.png");
    let result = frame.illustration();
    let mut s = Scene::default();
    let blue = 0x006cbb;
    let ink = 0x102a42;
    let dim = 0x3e5a71;
    let yellow = 0xffc845;
    s.fill(r(648., 0., 552., 638.), 0xf1f6fb);
    s.image(r(0., 0., 648., 638.), start);
    s.image(r(0., 638., 1200., 40.), idle);
    s.glyph("start", r(690., 37., 20., 20.), blue);
    s.heading(
        r(724., 30., 432., 34.),
        format!(
            "TenBar  {}     /     スタートと検索",
            env!("CARGO_PKG_VERSION")
        ),
        blue,
        17.,
    );
    for (y, label, heading) in [
        (98., "1", "⌘ を押して離す"),
        (214., "2", "そのまま「電卓」と入力"),
        (433., "3", "Enter で計算機を開く"),
    ] {
        s.fill(r(690., y, 34., 34.), blue);
        s.center(r(690., y, 34., 34.), label, WHITE, 20.);
        s.heading(r(742., y - 6., 422., 46.), heading, ink, 28.);
    }
    s.text(
        r(743., 142., 416., 33.),
        "左下のロゴや Ctrl ＋ Esc でも開きます",
        dim,
        18.,
    );
    s.detail(743., 266., r(48., 0., 288., 40.), input);
    s.glyph("down", r(756., 313., 17., 17.), blue);
    s.detail(743., 338., r(0., 100., 376., 52.), search);
    s.text(
        r(743., 477., 410., 31.),
        "↑ ↓ で候補を選択　　Esc で戻る",
        dim,
        18.,
    );
    s.fill(r(690., 539., 468., 1.), 0xcbdce9);
    s.heading(r(690., 556., 462., 30.), "⌘ が反応しないとき", blue, 18.);
    s.text(
        r(690., 588., 472., 33.),
        "右端の吹き出し → Windows キー → 入力監視",
        ink,
        18.,
    );
    s.border(r(1., 639., 46., 38.), yellow, 2.);
    s.border(r(1153., 639., 40., 38.), yellow, 2.);
    s.fill(r(1172., 600., 2., 36.), blue);
    s.glyph("down", r(1165., 620., 16., 18.), blue);
    frame.set(r(0., 0., 1200., 678.));
    frame.update(s);
    frame.snapshot("target/shots/overview.png");
    [frame.illustration(), result]
}

/// Render the task switcher and hover states with our own guide pages
/// as example document windows. Never call ScreenCaptureKit in demo mode.
fn window_examples(bar: &mut Bar, examples: [Id; 2]) {
    let cards: Vec<_> = [
        (1, "TenBar 操作ガイド", r(0., 0., 1200., 678.)),
        (2, "TenBar 検索の見本", r(0., 0., 818., 708.)),
    ]
    .into_iter()
    .map(|(id, title, frame)| Card {
        app: bar.apps[0].clone(),
        window: Some(Window {
            ax: None,
            title: title.into(),
            id,
            minimized: false,
            frame,
        }),
    })
    .collect();
    bar.dismiss();
    bar.open(Fly::View, Item::View, false);
    bar.cards = cards.clone();
    bar.images.update(1, Ok(examples[0].clone()));
    bar.images.update(2, Ok(examples[1].clone()));
    bar.draw_popup();
    bar.pop.snapshot("target/shots/view.png");
    bar.preview(0, cards, false);
    bar.images.update(1, Ok(examples[0].clone()));
    bar.images.update(2, Ok(examples[1].clone()));
    bar.hot = Some(Hit::Card(0));
    bar.draw_popup();
    let mut layer = Panel::preview_layer();
    layer.set(bar.screen);
    let mut scene = peek::surface(bar.screen, r(162., 42., 876., 495.), examples[0].clone());
    scene.image(
        r(
            bar.pop.frame.x,
            800. - bar.pop.frame.y - bar.pop.frame.h,
            bar.pop.frame.w,
            bar.pop.frame.h,
        ),
        bar.pop.illustration(),
    );
    scene.image(r(0., 760., 1200., 40.), bar.bar.illustration());
    layer.update(scene);
    layer.snapshot("target/shots/peek.png");
    bar.hot = Some(Hit::Close(1));
    bar.draw_popup();
    let close = bar
        .hits
        .iter()
        .find(|(hit, _)| *hit == Hit::Close(1))
        .unwrap()
        .1;
    assert_eq!(
        bar.hit_at(close.x + close.w / 2., close.y + close.h / 2.),
        Some(Hit::Close(1))
    );
    let cards: Vec<_> = bar
        .hits
        .iter()
        .filter_map(|(hit, rect)| matches!(hit, Hit::Card(_)).then_some(rect))
        .collect();
    assert_eq!(cards.len(), 2);
    assert!(cards[0].w > cards[1].w);
    bar.pop.snapshot("target/shots/hover.png");
    bar.dismiss();
    assert!(bar.images.is_empty() && bar.receiver.is_none() && bar.peek_layer.is_none());
}

fn resize_checks(time: Date) {
    let mut bar = Bar::new(PathBuf::new(), true);
    bar.time = time;
    bar.screen = r(0., 0., 860., 800.);
    bar.config.locked = false;
    bar.running = bar
        .catalog
        .iter()
        .filter(|a| {
            a.path.starts_with("/System/Applications/") && !bar.config.pins.contains(&a.path)
        })
        .take(12)
        .cloned()
        .enumerate()
        .map(|(i, mut a)| {
            a.pid = 2200 + i as i32;
            a
        })
        .collect();
    for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
        bar.config.edge = edge;
        bar.layout();
        let frame = bar.bar.frame;
        let (x, y) = match edge {
            Edge::Bottom => (490., 2.),
            Edge::Top => (490., frame.h - 2.),
            Edge::Left => (frame.w - 2., 202.),
            Edge::Right => (2., 202.),
        };
        let before = bar.config.clone();
        bar.bar_mouse(x, y, Pointer::Down, 0);
        bar.bar_mouse(-30., -40., Pointer::Drag, 0);
        bar.bar_mouse(-30., -40., Pointer::Up, 0);
        assert!(bar.down.is_none());
        assert_eq!(bar.bar.frame, frame);
        assert_eq!(bar.config, before);
    }
    bar.config.edge = Edge::Bottom;
    bar.config.bar_rows = 2;
    bar.layout();
    assert_eq!(bar.bar.frame.h, 80.);
    assert_eq!(bar.search_box(), None);
    bar.bar.snapshot("target/shots/resize.png");

    bar.running.clear();
    bar.layout();
    let frame = bar.bar.frame;
    let before = bar.config.clone();
    assert_eq!(bar.item_at(500., 55.), None);
    bar.bar_mouse(500., 55., Pointer::Down, 0);
    bar.bar_mouse(0., -300., Pointer::Drag, 0);
    bar.bar_mouse(0., -300., Pointer::Up, 0);
    assert_eq!(bar.config, before);
    assert_eq!(bar.bar.frame, frame);

    // The same gestures still move a pinned app into another slot.
    let first = bar.cell(Item::App(0));
    let second = bar.cell(Item::App(1));
    let (x, y) = (second.x + second.w - 2., second.y + second.h / 2.);
    bar.bar_mouse(first.x + 5., first.y + 2., Pointer::Down, 0);
    bar.bar_mouse(x, y, Pointer::Drag, 0);
    bar.bar_mouse(x, y, Pointer::Up, 0);
    assert_eq!(bar.config.pins[1], before.pins[0]);
    assert_eq!(bar.bar.frame, frame);
}
fn start_resize_checks(bar: &mut Bar) {
    bar.dismiss();
    bar.config = Config::default();
    bar.screen = r(0., 0., 1200., 800.);
    bar.layout();
    bar.start();
    assert_eq!(bar.pop.frame.w, 648.);
    bar.pop_mouse(647., 310., Pointer::Down, 0);
    bar.pop_mouse(930., 310., Pointer::Drag, 0);
    bar.pop_mouse(930., 310., Pointer::Up, 0);
    assert_eq!(bar.pop.frame.w, 972.);
    bar.pop_mouse(415., 1., Pointer::Down, 0);
    bar.pop_mouse(415., 238., Pointer::Drag, 0);
    bar.pop_mouse(415., 0., Pointer::Up, 0);
    assert_eq!(bar.pop.frame.h, 400.);
    let frame = bar.pop.frame;
    let tiles = bar
        .hits
        .iter()
        .filter(|(hit, _)| matches!(hit, Hit::Tile(..)))
        .count();
    assert_eq!(tiles, bar.config.tiles.len());
    for (hit, b) in &bar.hits {
        if let Hit::Tile(i, _) = hit {
            assert!(b.x + b.w <= frame.w && b.y + b.h <= frame.h);
            if *i == 6 {
                assert_eq!(b.x, 648.);
                assert_eq!(b.y, 48.);
            }
        }
    }
    bar.pop.snapshot("target/shots/wide.png");
    bar.dismiss();
    bar.start();
    assert_eq!(bar.pop.frame, frame);
    bar.type_search("電卓".to_owned());
    bar.keyboard(53);
    assert_eq!(bar.pop.frame, frame);
    bar.dismiss();
}
