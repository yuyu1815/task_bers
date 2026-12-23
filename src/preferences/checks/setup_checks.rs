use super::*;
use crate::{
    dock::{Dock, Feedback},
    update::location::Problem,
};
use std::time::{Duration, Instant};
use tenbar::setup::{ACCESS, CAPTURE, INPUT, Mac, Permission, Requests, Side};

fn check_targets(p: &Preferences) {
    let (w, h) = (p.panel.frame.w, p.panel.frame.h);
    let reading: Vec<_> = p
        .reading
        .iter()
        .filter(|node| node.target.is_some())
        .collect();
    assert_eq!(reading.len(), p.targets.len());
    for (index, (target, a)) in p.targets.iter().enumerate() {
        assert!(
            a.x >= 0. && a.y >= 0. && a.w > 0. && a.h > 0. && a.x + a.w <= w && a.y + a.h <= h,
            "{w}x{h} {target:?} {a:?}"
        );
        for (other, b) in &p.targets[..index] {
            assert!(*target != *other);
            assert!(
                a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y,
                "overlap: {target:?} {other:?} {a:?} {b:?}"
            );
        }
        let node = reading.iter().find(|n| n.target == Some(*target)).unwrap();
        assert_eq!(node.frame, *a);
        assert!(!node.label.is_empty());
        if let Target::Action(i, j) = *target {
            let row = &p.rows[i];
            let Kind::Step(step) = &row.kind else {
                panic!()
            };
            assert_eq!(
                node.label,
                format!("{}、{}、{}", row.title, step.status, step.actions[j].0)
            );
        }
    }
    p.panel.check_children(&p.reading, None);
}

fn keyboard(p: &mut Preferences, b: &mut Bar) {
    let mut expected = vec![
        Target::Back,
        Target::Minimize,
        Target::Zoom,
        Target::Close,
        Target::Finish,
        Target::Page(Page::Home),
    ];
    for (i, row) in p.rows.iter().enumerate().filter(|(_, row)| row.active()) {
        expected.push(Target::Item(i));
        if let Kind::Step(step) = &row.kind {
            expected.extend((0..step.actions.len()).map(|j| Target::Action(i, j)));
        }
    }
    let initial = p.focus.unwrap();
    for _ in 0..expected.len() {
        p.input(b, Input::Key(48));
        let focus = p.focus.unwrap();
        let index = expected.iter().position(|t| *t == focus).unwrap();
        expected.swap_remove(index);
        let (_, rect) = p
            .targets
            .iter()
            .find(|(t, _)| *t == focus)
            .unwrap_or_else(|| panic!("cannot reach {focus:?} at {:?}", p.panel.frame));
        if matches!(focus, Target::Action(..) | Target::Finish) {
            assert_eq!(rect.h, 32.);
        }
        check_targets(p);
    }
    assert_eq!(p.focus, Some(initial));
    p.input(b, Input::Key(tenbar::launcher::BACK_TAB));
    p.input(b, Input::Key(124));
    assert_eq!(p.focus, Some(initial));
}

fn snapshot(p: &mut Preferences, bar: &mut Bar, name: &str) {
    let len = p.rows.len();
    for (w, h) in [
        (540., 400.),
        (600., 400.),
        (625., 422.),
        (726., 554.),
        (1000., 400.),
        (1000., 760.),
        (1280., 900.),
    ] {
        p.panel.set(r(0., 0., w, h));
        p.scroll = 0.;
        p.focus_setup(bar);
        assert_eq!(p.rows.len(), len);
        check_targets(p);
        if (w, h) == (1000., 760.) {
            p.panel.snapshot(&format!("target/shots/{name}.png"));
        }
        if w == 540. {
            p.panel
                .snapshot(&format!("target/shots/{name}-compact.png"));
        }
        keyboard(p, bar);
        p.input(bar, Input::Key(119));
        check_targets(p);
    }
    p.panel.set(r(0., 0., 1000., 760.));
    p.scroll = 0.;
    p.focus_setup(bar);
}

pub(super) fn run() {
    let mut b = Bar::new(Default::default(), true);
    b.screen = r(0., 0., 1200., 800.);
    b.setup.dock = Dock {
        available: true,
        ..Default::default()
    };
    b.show_setup(Open::Fresh);
    let mut p = b.preferences.take().unwrap();
    assert_eq!(p.checklist.selected, Some(ACCESS));
    assert!(b.config.setup.open);
    snapshot(&mut p, &mut b, "setup");
    let primary = p.focus.unwrap();
    assert!(matches!(primary, Target::Action(_, 0)));
    // Exercise the real accessibility press selector through the event queue.
    crate::QUEUE.take();
    p.panel.check_children(&p.reading, Some(primary));
    let press = crate::QUEUE
        .take()
        .into_iter()
        .find_map(|event| match event {
            crate::Event::Preferences(input @ Input::Press(..)) => Some(input),
            _ => None,
        })
        .unwrap();
    p.input(&mut b, press);
    assert!(b.setup.requests.settings(b.setup.os, Permission::Access));
    assert_eq!(p.focus, Some(primary));
    snapshot(&mut p, &mut b, "setup-waiting");
    // A stale accessibility element must not run its replacement action.
    let before = b.setup_facts();
    b.ax = true;
    b.have_keys = true;
    b.preferences = Some(p);
    b.update_setup(before);
    let mut p = b.preferences.take().unwrap();
    assert_eq!(p.checklist.selected, Some(CAPTURE));
    assert!(p.focus.is_some() && p.focus != Some(primary));
    p.input(&mut b, press);
    assert!(!b.setup.requests.settings(b.setup.os, Permission::Capture));
    snapshot(&mut p, &mut b, "setup-capture");
    p.input(&mut b, Input::Key(36));
    assert!(b.setup.requests.settings(b.setup.os, Permission::Capture));
    p.input(&mut b, Input::Key(48));
    let Some(Target::Action(row, 1)) = p.focus else {
        panic!()
    };
    p.down = p.focus;
    let start = Instant::now() - Duration::from_secs(6);
    b.setup
        .requests
        .press(b.setup.os, Permission::Capture, false, start, |_| ());
    p.refresh(&b);
    assert_eq!(p.down, None);
    assert_eq!(p.focus, Some(Target::Action(row, 2)));
    snapshot(&mut p, &mut b, "setup-restart");
    p.input(&mut b, Input::Key(48));
    p.input(&mut b, Input::Key(36)); // No relaunch in demo.
    let before = b.setup_facts();
    b.capture = true;
    b.preferences = Some(p);
    b.update_setup(before);
    let mut p = b.preferences.take().unwrap();
    assert_eq!(p.checklist.selected, Some(Step::Dock));
    snapshot(&mut p, &mut b, "setup-dock");
    p.input(&mut b, Input::Key(49)); // No Dock write in demo.
    assert_eq!(b.config.setup.dock_before, None);
    b.setup.dock.available = false;
    p.refresh(&b);
    assert!(
        p.reading
            .iter()
            .any(|n| n.label.contains("Dock の設定を開く"))
    );
    assert!(p.reading.iter().all(|n| !n.label.contains("左に移す")));
    b.setup.dock.available = true;
    b.setup.dock.autohide = true;
    b.config.edge = tenbar::model::Edge::Left;
    b.setup.dock.side = Side::Left;
    snapshot(&mut p, &mut b, "setup-dock-left");
    assert!(
        p.reading
            .iter()
            .any(|n| n.label.contains("左（自動非表示）、Dock を右に移す"))
    );
    b.config.edge = tenbar::model::Edge::Bottom;
    b.setup.dock.side = Side::Bottom;
    b.setup.dock.autohide = false;
    b.setup.dock.managed = true;
    p.refresh(&b);
    assert!(p.reading.iter().all(|n| !n.label.contains("左に移す")));
    snapshot(&mut p, &mut b, "setup-dock-managed");
    b.setup.dock.managed = false;
    b.setup.feedback = Feedback::Failed;
    snapshot(&mut p, &mut b, "setup-dock-failed");
    b.setup.feedback = Feedback::Moving;
    p.focus_setup(&b);
    let Some(Target::Item(dock)) = p.focus else {
        panic!()
    };
    b.setup.feedback = Feedback::Moved;
    b.config.setup.dock_before = Some(2);
    b.config.setup.dock_after = Some(3);
    b.setup.dock.side = Side::Left;
    p.refresh(&b);
    assert_eq!(p.focus, Some(Target::Action(dock, 0)));
    snapshot(&mut p, &mut b, "setup-dock-done");
    assert!(p.reading.iter().any(|n| n.label.contains("元に戻す")));
    click(&mut p, &mut b, Target::Action(dock, 1)); // No restore in demo.
    assert_eq!(b.config.setup.dock_after, Some(3));
    b.setup.dock.side = Side::Right;
    p.refresh(&b);
    assert!(p.reading.iter().all(|n| !n.label.contains("元に戻す")));
    b.setup.dock.side = Side::Left;
    p.focus_setup(&b);
    p.input(&mut b, Input::Key(36));
    assert_eq!(p.checklist.selected, Some(Step::Login));
    b.login = 2;
    snapshot(&mut p, &mut b, "setup-login");
    p.input(&mut b, Input::Key(36));
    assert_eq!(b.login, 2);
    b.login = 1;
    p.checklist.advance(b.setup_facts(), &b.config.setup);
    assert_eq!(p.checklist.selected, None);
    snapshot(&mut p, &mut b, "setup-done");
    let switch = p
        .rows
        .iter()
        .position(|row| row.title == "自動更新")
        .unwrap();
    let update = b.config.auto_update;
    click(&mut p, &mut b, Target::Item(switch));
    assert_ne!(b.config.auto_update, update);
    click(&mut p, &mut b, Target::Item(switch));
    assert_eq!(b.config.auto_update, update);
    b.login = 0;
    b.ax = false;
    b.have_keys = false;
    b.capture = false;
    b.setup.requests = Requests::default();
    b.setup.os = Mac::SelectedApps;
    b.config.setup.dock_before = None;
    b.config.setup.dock_after = None;
    b.setup.feedback = Feedback::Idle;
    p.begin_setup(&mut b, Open::Manual(None));
    snapshot(&mut p, &mut b, "setup-27");
    b.ax = true;
    b.have_keys = true;
    snapshot(&mut p, &mut b, "setup-27-granted");
    b.ax = false;
    b.have_keys = false;
    p.focus_setup(&b);
    p.input(&mut b, Input::Key(48));
    p.input(&mut b, Input::Key(49));
    assert_eq!(p.checklist.selected, Some(CAPTURE));
    assert!(b.setup_facts().needs_input(&b.config.setup));
    b.setup.os = Mac::Classic;
    p.begin_setup(&mut b, Open::Manual(Some(INPUT)));
    snapshot(&mut p, &mut b, "setup-input");
    b.setup.location = Some(Problem::Translocated);
    p.begin_setup(&mut b, Open::Manual(Some(INPUT)));
    assert_eq!(p.checklist.selected, Some(Step::Location));
    snapshot(&mut p, &mut b, "setup-location");
    assert!(p.rows.iter().all(|r| !matches!(&r.kind, Kind::Step(step) if step.id != Step::Location && (r.active() || !step.actions.is_empty()))));
    let rows = p.rows.len();
    b.store.dirty = true;
    b.updates.status = crate::update::Status::Disabled("インストール先は読み取り専用です");
    b.setup.location = Some(Problem::ReadOnly);
    p.refresh(&b);
    assert_eq!(p.rows.len(), rows);
    assert!(!p.rows[switch].active());
    snapshot(&mut p, &mut b, "setup-readonly");
    b.store.dirty = false;
    b.updates.status = crate::update::Status::Idle;
    b.setup.location = None;
    b.setup.copies = true;
    b.setup.similar = vec!["uBar", "Taskbar"];
    b.failed_keys.push(None);
    p.begin_setup(&mut b, Open::Upgrade);
    snapshot(&mut p, &mut b, "setup-copies");
    b.setup.copies = false;
    b.preferences = Some(p);
    b.preferences_input(Input::Key(53));
    assert!(!b.preferences_open() && !b.config.setup.open);
    assert!(b.config.setup.skipped_accessibility && b.config.setup.skipped_capture);
    for (hit, step) in [
        (Hit::PreviewSetup(0), CAPTURE),
        (Hit::Access, ACCESS),
        (Hit::Capture, CAPTURE),
        (Hit::Input, INPUT),
    ] {
        b.action(hit, false);
        assert!(b.setup_open());
        assert_eq!(
            b.preferences.as_ref().unwrap().checklist.selected,
            Some(step)
        );
        b.preferences_input(Input::Close);
        assert!(!b.config.setup.open);
    }
    b.ax = true;
    b.capture = true;
    b.have_keys = true;
    for hit in [Hit::Access, Hit::Capture, Hit::Input] {
        b.action(hit, false);
        assert!(!b.preferences_open()); // Settings URL only, suppressed in demo.
    }
    b.capture = false;
    b.show_preferences(Page::Access);
    let mut p = b.preferences.take().unwrap();
    p.refresh(&b);
    assert!(
        p.rows
            .iter()
            .any(|r| r.title.contains("不要（⌘ 単押しは有効）"))
    );
    b.have_keys = false;
    b.ax = false;
    p.refresh(&b);
    let link = p
        .rows
        .iter()
        .position(|r| r.title == "はじめの設定を開く")
        .unwrap();
    click(&mut p, &mut b, Target::Item(link));
    assert_eq!(p.checklist.selected, Some(ACCESS));
    assert!(b.preferences.is_none());
    b.preferences = Some(p);
    b.preferences_input(Input::Key(53));
    b.show_preferences(Page::Access);
    let mut p = b.preferences.take().unwrap();
    let capture = p
        .rows
        .iter()
        .position(|r| r.title.starts_with("画面収録　"))
        .unwrap();
    click(&mut p, &mut b, Target::Item(capture));
    assert_eq!(p.checklist.selected, Some(CAPTURE));
    click(&mut p, &mut b, Target::Back);
    assert_eq!(p.page, Page::Access);
    b.preferences = Some(p);
    for target in [Target::Back, Target::Close, Target::Finish] {
        b.show_setup(Open::Manual(None));
        let p = b.preferences.as_ref().unwrap();
        let rect = p.targets.iter().find(|(t, _)| *t == target).unwrap().1;
        for event in [Pointer::Down, Pointer::Up] {
            b.preferences_input(Input::Mouse(rect.x + 2., rect.y + 2., event));
        }
        assert!(!b.config.setup.open);
        assert_eq!(b.preferences_open(), target == Target::Back);
    }
    // Follow the same command path as update suspension, without starting
    // the updater. A passive window must not turn into a user dismissal.
    b.config.setup = Default::default();
    b.show_setup(Open::Upgrade);
    let saved = b.config.setup.clone();
    assert!(saved.open && !saved.skipped_accessibility);
    for input in [
        Input::Focus,
        Input::Resize,
        Input::Move(10., 30.),
        Input::Blur,
    ] {
        b.preferences_input(input);
        assert!(b.preferences_open() && !b.preferences_busy());
    }
    b.preferences_input(Input::Suspend);
    assert!(!b.preferences_open());
    assert_eq!(b.config.setup, saved);
    let facts = b.setup_facts();
    let mut startup = tenbar::setup::Startup::new(&saved, false, false, facts);
    startup.relaunched(false);
    let resume = startup.take(facts, &mut b.config.setup).unwrap();
    assert_eq!(resume, Open::Resume);
    assert!(!resume.focus());
    b.show_setup(resume);
    assert!(!b.preferences_busy());
    b.preferences_input(Input::Key(48));
    assert!(b.preferences_busy());
    b.preferences_input(Input::Close);
    assert!(!b.config.setup.open && b.config.setup.skipped_accessibility);
    b.show_setup(Open::Manual(None));
    assert!(b.preferences_busy());
    b.preferences_input(Input::Close);
    println!(
        "Verified setup, permission links, keyboard, Dock fallback, text widths and native accessibility children at seven sizes"
    );
}
