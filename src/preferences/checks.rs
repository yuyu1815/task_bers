//! Exercise the same views and event handlers as the live Settings window.
//! Only the fixture model is mutated. No applications or permissions are opened.
use super::*;
mod setup_checks;
pub(crate) fn run(time: tenbar::calendar::Date) {
    setup_checks::run();
    let mut bar = Bar::new(std::path::PathBuf::new(), true);
    bar.time = time;
    bar.screen = r(0., 0., 1200., 800.);
    bar.settings_menu();
    let menu = bar.pop.illustration();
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
        (Page::Update, "update"),
        (Page::Colors, "test-colors"),
        (Page::Start, "test-start-page"),
        (Page::Preview, "test-preview-page"),
    ] {
        p.visit(&bar, page, false);
        p.panel.snapshot(&format!("target/shots/{name}.png"));
        if page == Page::Access {
            p.panel.snapshot("target/shots/setup-access.png");
        }
        if page == Page::Area {
            settings_path(menu.clone(), p.panel.illustration());
        }
    }
    p.visit(&bar, Page::Taskbar, false);
    p.scroll_by(&bar, 388.);
    p.panel.snapshot("target/shots/taskbar-area.png");
    p.scroll_by(&bar, -500.);
    let size = p
        .rows
        .iter()
        .position(|r| r.title == "タスク バーの段数")
        .unwrap();
    click(&mut p, &mut bar, Target::Item(size));
    assert!(p.dropdown.is_some());
    p.panel.snapshot("target/shots/test-combo.png");
    p.input(&mut bar, Input::Key(53));
    assert!(p.dropdown.is_none() && p.shown);
    click(&mut p, &mut bar, Target::Item(size));
    click(&mut p, &mut bar, Target::Pick(1));
    assert_eq!((bar.config.bar_rows, bar.bar.frame.h), (2, 80.));
    let position = p
        .rows
        .iter()
        .position(|r| r.title == "画面上のタスク バーの位置")
        .unwrap();
    click(&mut p, &mut bar, Target::Item(position));
    click(&mut p, &mut bar, Target::Pick(0));
    assert_eq!(p.rows[size].title, "タスク バーの幅");
    click(&mut p, &mut bar, Target::Item(size));
    click(&mut p, &mut bar, Target::Pick(2));
    assert_eq!((bar.config.vertical_width, bar.bar.frame.w), (96, 96.));
    click(&mut p, &mut bar, Target::Item(size));
    click(&mut p, &mut bar, Target::Pick(0));
    click(&mut p, &mut bar, Target::Item(position));
    click(&mut p, &mut bar, Target::Pick(3));
    assert_eq!(bar.bar.frame.h, 80.);
    click(&mut p, &mut bar, Target::Item(size));
    click(&mut p, &mut bar, Target::Pick(0));
    check_links(&mut p, &mut bar);
    exercise(&mut p, &mut bar);
    assert!(
        bar.cells
            .iter()
            .any(|(i, _)| *i == tenbar::layout::Item::Settings)
    );
    p.previous.clear();
    p.visit(&bar, Page::Taskbar, false);
    click(&mut p, &mut bar, Target::Back);
    assert_eq!(p.page, Page::Home);
    bar.preferences = Some(p);
    bar.command(Command::CloseSettings);
    assert!(!bar.preferences_open());
    assert!(
        !bar.cells
            .iter()
            .any(|(i, _)| *i == tenbar::layout::Item::Settings)
    );
    println!(
        "Verified Settings pages, maximized window switch, tile editor, notification rows, scrolling and dropdown dismissal"
    );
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
    p.visit(bar, super::Page::Update, false);
    assert!(
        p.rows
            .iter()
            .any(|row| row.title.contains(env!("CARGO_PKG_VERSION")))
    );
    let automatic = p
        .rows
        .iter()
        .position(|row| matches!(row.operation(), Some(Operation::AutoUpdate)))
        .unwrap();
    click(p, bar, Item(automatic));
    assert!(!bar.config.auto_update);
    click(p, bar, Item(automatic));
    assert_eq!(bar.config, before);
    let check = p
        .rows
        .iter()
        .position(|row| row.title == "今すぐ確認")
        .unwrap();
    click(p, bar, Item(check)); // demo never starts a worker
    use crate::update::{Status, Version};
    assert_eq!(bar.updates.status, Status::Idle);
    let mut next = Version::current();
    next.0[2] += 1;
    for status in [
        Status::Checking,
        Status::Current,
        Status::Downloading(next),
        Status::Ready(next),
        Status::Preparing,
        Status::Failed("アプリの版と公開タグが一致しません"),
        Status::Disabled("アドホック署名では更新元を確認できません"),
    ] {
        bar.updates.status = status;
        p.refresh(bar);
        assert!(p.rows.iter().any(|r| r.title == status.label()));
        let enabled = |title| p.rows.iter().any(|r| r.title == title && r.active());
        assert_eq!(
            enabled("再起動して更新"),
            matches!(status, Status::Ready(_))
        );
        assert_eq!(
            p.rows
                .iter()
                .any(|r| r.title.contains("保存した音量と消音を戻します")),
            matches!(status, Status::Ready(_))
        );
        assert_eq!(
            enabled("今すぐ確認"),
            matches!(status, Status::Current | Status::Failed(_))
        );
        assert_eq!(
            enabled("TenBar を自動的に更新する"),
            !matches!(status, Status::Disabled(_))
        );
        match status {
            Status::Ready(_) => p.panel.snapshot("target/shots/test-update-ready.png"),
            Status::Disabled(_) => p.panel.snapshot("target/shots/test-update-disabled.png"),
            _ => (),
        }
    }
    bar.updates.status = Status::Idle;
    p.visit(bar, super::Page::Taskbar, false);
    click(p, bar, Item(0));
    assert_ne!(before.auto_hide, bar.config.auto_hide);
    click(p, bar, Item(0));
    assert_eq!(before, bar.config);
    p.scroll_by(bar, p.max_scroll);
    p.panel.snapshot("target/shots/window-fit.png");
    let maximized = p
        .rows
        .iter()
        .position(|row| row.title == "最大化した窓と重なったらバーを隠す")
        .unwrap();
    click(p, bar, Item(maximized));
    assert!(p.shown && before.hide_maximized != bar.config.hide_maximized);
    click(p, bar, Item(maximized));
    assert_eq!(before, bar.config);

    let tiled = p
        .rows
        .iter()
        .position(|r| r.title == "バーに重なる分割窓を縮める")
        .unwrap();
    assert!(!bar.ax && bar.config.fit_tiled);
    click(p, bar, Item(tiled));
    assert!(!bar.config.fit_tiled && !p.rows[tiled].active());
    assert!(
        p.rows
            .iter()
            .any(|r| r.title == "アクセシビリティを開く（窓の調整は未許可）")
    );
    bar.ax = true;
    p.refresh(bar);
    click(p, bar, Item(tiled));
    assert_eq!(before, bar.config);
    bar.ax = false;

    p.visit(bar, super::Page::Start, false);
    click(p, bar, Item(0));
    assert!(p.shown && bar.fly == crate::ui::Fly::Start && bar.launcher.edit_tiles);
    bar.dismiss();
    assert!(p.shown && bar.fly == crate::ui::Fly::None);
    assert_eq!(before, bar.config);
    p.visit(bar, super::Page::Taskbar, false);
    for q in [
        "時計",
        "音量",
        "Bluetooth",
        "システムトレー",
        "システム トレイ",
        "ログイン",
        "更新",
        "自動更新",
        "アップデート",
        "今すぐ確認",
        "再起動して更新",
    ] {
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
            super::Page::Setup,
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

// Simulate a result already returned from the worker. This uses the same
// rows and switches as a live link, without enumerating any other process.
fn check_links(p: &mut Preferences, bar: &mut Bar) {
    let original = bar.config.clone();
    let old_ax = bar.ax;
    let fake = |id: &str, binding: u64| Source::Extra {
        bundle: "demo.example".into(),
        identifier: id.into(),
        name: "テスト項目".into(),
        path: "/System/Applications/Notes.app".into(),
        menu: true,
        binding,
    };
    let find = |p: &Preferences| {
        p.rows
            .iter()
            .position(|r| matches!(r.kind, Kind::Indicator { .. }))
    };
    for src in [fake("id:example", 0), fake("session", 42)] {
        bar.ax = false;
        p.extras = vec![src.clone()];
        p.visit(bar, Page::Extras, false);
        assert_eq!(find(p), None);
        let before = (!src.temporary()).then(|| p.panel.illustration());
        bar.ax = true;
        p.refresh(bar);
        let row = find(p).unwrap();
        click(p, bar, Target::Item(row));
        let i = bar
            .config
            .tray
            .iter()
            .position(|e| e.source.current(&src))
            .unwrap();
        assert_eq!(bar.config.pins, original.pins);
        assert!(bar.config.tray[i].visible);
        assert!(matches!(p.rows[row].kind, Kind::Indicator { on: true, .. }));
        if let Some(before) = before {
            menu_path(before, p.panel.illustration(), bar, i);
        }
        // Only a stable identifier can be used after settings are read back.
        let saved = serde_json::to_vec(&bar.config).unwrap();
        bar.config = serde_json::from_slice(&saved).unwrap();
        assert_eq!(bar.config.tray[i].source.current(&src), !src.temporary());
        if src.temporary() {
            bar.config.tray[i].visible = false;
            p.extras = vec![fake("session", 53)];
            p.refresh(bar);
            let pending = find(p).unwrap();
            assert!(matches!(
                p.rows[pending].kind,
                Kind::Indicator { on: false, .. }
            ));
            click(p, bar, Target::Item(pending));
            assert_eq!(bar.config.tray[i].source.binding(), 53);
            assert!(!bar.config.tray[i].visible);
            // A menu-bar action can see a revoked grant before the timer.
            bar.observe_access(false);
            assert_eq!(bar.config.tray[i].source.binding(), 0);
            bar.observe_access(true);
            p.refresh(bar);
            click(p, bar, Target::Item(pending));
            assert_eq!(bar.config.tray[i].source.binding(), 53);
        }
        let remove = find(p).unwrap();
        click(p, bar, Target::Item(remove));
        assert_eq!(bar.config, original);
        bar.ax = false;
        p.poll(bar);
        assert!(p.extras.is_empty());
    }
    bar.ax = old_ax;
}

// Illustrate a fixture before and after selecting a menu extra. Derive the
// destination from the registered cell so a missing button fails the test.
fn menu_path(before: mac::Id, selected: mac::Id, b: &Bar, i: usize) {
    use crate::paint::{Scene, WHITE};
    use tenbar::layout::Item;
    let mut frame = Panel::new(true);
    let mut s = Scene::default();
    let page = r(0., 0., 1000., 296.);
    let (blue, ink, gold) = (0x006abb, 0x183552, 0xffc845);
    s.fill(page, 0xf1f6fb);
    for (x, n, title) in [
        (18., "1", "TenBar を許可"),
        (281., "2", "項目を調べてオンにする"),
        (716., "3", "時計の横から開く"),
    ] {
        s.fill(r(x, 20., 32., 32.), blue);
        s.center(r(x, 20., 32., 32.), n, WHITE, 18.);
        s.heading(r(x + 44., 16., 280., 40.), title, ink, 21.);
    }
    for x in [264., 698.] {
        s.fill(r(x, 20., 1., 191.), 0xcbdce9);
    }
    s.detail(20., 98., r(11., 179., 226., 41.), before);
    s.border(r(20., 98., 226., 41.), gold, 2.);
    s.detail(281., 68., r(12., 177., 401., 102.), selected);
    s.border(r(287., 74., 114., 34.), gold, 2.);
    s.border(r(578., 116., 100., 40.), gold, 2.);
    let left = b.cell(Item::Tray).x;
    let width = b.bar.frame.w - left;
    let (_, button) = b.cells.iter().find(|(k, _)| *k == Item::Extra(i)).unwrap();
    assert!(width <= 282. && button.x >= left);
    let dx = (849. - width / 2.).round();
    s.detail(dx, 98., r(left, 0., width, 40.), b.bar.illustration());
    s.border(r(dx + button.x - left, 98., button.w, 40.), gold, 2.);
    for (x, w, label) in [
        (0., 264., "許可済みなら 2 へ"),
        (264., 434., "「テスト項目」は操作見本です"),
        (698., 302., "元の項目は Mac 上部に残ります"),
    ] {
        s.center(r(x, 176., w, 32.), label, ink, 16.);
    }
    s.fill(r(0., 230., 1000., 66.), 0x173955);
    s.center(
        r(0., 230., 1000., 66.),
        "設定　→　通知領域　→　Mac のメニューバーから追加",
        WHITE,
        20.,
    );
    frame.set(page);
    frame.update(s);
    frame.snapshot("target/shots/menu-flow.png");
}

// A small route map made from the two native views. The detail crops leave
// the remaining controls visible for orientation at inline reading sizes.
fn settings_path(menu: mac::Id, area: mac::Id) {
    use crate::paint::{Scene, WHITE};
    let mut frame = Panel::new(true);
    let mut s = Scene::default();
    let page = r(0., 0., 1000., 334.);
    let (blue, ink, gold) = (0x006abb, 0x183552, 0xffc845);
    s.fill(page, 0xf1f6fb);
    for (x, n, label) in [
        (18., "1", "バーの余白を右クリック"),
        (353., "2", "左の「通知領域」"),
        (654., "3", "目的に合わせて選ぶ"),
    ] {
        s.fill(r(x, 20., 32., 32.), blue);
        s.center(r(x, 20., 32., 32.), n, WHITE, 18.);
        s.heading(r(x + 44., 16., 270., 40.), label, ink, 21.);
    }
    s.detail(18., 84., r(0., 120., 298., 155.), menu);
    s.border(r(20., 122., 294., 36.), gold, 3.);
    s.detail(353., 68., r(0., 231., 263., 188.), area.clone());
    s.border(r(357., 178., 255., 48.), gold, 3.);
    s.detail(654., 68., r(324., 46., 328., 188.), area);
    s.border(r(665., 128., 307., 113.), gold, 3.);
    for x in [315., 616.] {
        s.center(r(x, 129., 38., 64.), "→", blue, 26.);
    }
    s.fill(r(0., 272., 1000., 62.), 0x173955);
    s.glyph("settings", r(106., 290., 26., 26.), WHITE);
    s.center(
        r(135., 272., 760., 62.),
        "スタートの歯車からも開けます。設定の検索は ⌘ ＋ F です。",
        WHITE,
        19.,
    );
    frame.set(page);
    frame.update(s);
    frame.snapshot("target/shots/settings-flow.png");
}
