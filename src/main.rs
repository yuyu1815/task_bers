mod brightness;
mod dock;
mod keys;
mod mac;
mod menu;
mod paint;
mod panel;
mod power;
mod preferences;
mod render;
mod sound;
mod status;
mod ui;
mod update;
mod windows;

use objc2::{class, msg_send, rc::autoreleasepool, runtime::AnyObject};
use std::{cell::RefCell, collections::VecDeque, fs, path::PathBuf};
use ui::Bar;

#[derive(Clone, Copy, Debug)]
enum Pointer {
    Down,
    Up,
    Drag,
    Middle,
    Right,
    Wheel(f64),
}
enum Event {
    Key(keys::Key),
    Mouse(bool, f64, f64, Pointer, usize),
    Input(u16),
    TaskbarSettings,
    Preferences(preferences::Input),
    Submenu(f64, f64, Pointer),
    Text,
    Tick,
    Workspace { woke: bool },
    Screens,
    DropApp(String),
    Outside,
}
thread_local! {
    static STATE:RefCell<Option<Bar>>=const{RefCell::new(None)};
    static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};
}
fn queue(e: Event) {
    QUEUE.with_borrow_mut(|q| q.push_back(e));
}
fn dispatch(e: Event) {
    queue(e);
    // Alerts may run a nested event loop. Finish the current
    // operation before interpreting a selection or a focus change.
    STATE.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return;
        };
        if let Some(bar) = state.as_mut() {
            while let Some(event) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
                bar.handle(event)
            }
        }
    })
}
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
        .join("Library/Application Support/TenBar")
}
fn main() {
    autoreleasepool(|_| unsafe {
        let app = mac::app();
        let _: bool = msg_send![&*app,setActivationPolicy:1isize];
        let _: () = msg_send![&*app, finishLaunching];
        let option = std::env::args().nth(1);
        if option.as_deref() == Some("--check-mixer") {
            match sound::check_mixer() {
                Ok(report) => print!("{report}"),
                Err(reason) => {
                    eprintln!("Mixer check: {reason}");
                    std::process::exit(1);
                }
            }
            return;
        }
        if option.as_deref() == Some("--permissions") {
            // Preflight only. No event tap, AX enumeration, screen content,
            // new permission requests, or changes to the running instance.
            for (name, allowed) in [
                ("入力監視", keys::input_access()),
                ("アクセシビリティ", windows::trusted()),
                ("画面収録", windows::screen_preflight()),
            ] {
                println!(
                    "{}  {name}",
                    if allowed {
                        "✓ 許可済み"
                    } else {
                        "○ 未許可　"
                    }
                );
            }
            return;
        }
        #[cfg(debug_assertions)]
        if option.as_deref() == Some("--check-controls") {
            println!(
                "battery={:?} brightness={} volume={} mute={} mixer={:?}",
                status::Battery::read().map(|v| v.is_some()),
                brightness::Level::sample(0).is_some(),
                sound::read().is_some(),
                sound::device().is_some_and(sound::can_mute),
                sound::Mixer::candidate_count()
            );
            return;
        }
        #[cfg(debug_assertions)]
        if option.as_deref() == Some("--diagnose") {
            println!(
                "screens={:?} apps={} catalog={} accessibility={} capture={} login={} volume={:?}",
                mac::screens(),
                mac::running().len(),
                mac::catalog().len(),
                windows::trusted(),
                windows::screen_access(),
                mac::login_status(),
                sound::read()
            );
            println!(
                "input sources={} active={}",
                status::Input::available().len(),
                status::Input::current().label()
            );
            for a in mac::running() {
                println!("pid={} windows={}", a.pid, windows::list(a.pid).len());
            }
            return;
        }
        #[cfg(debug_assertions)]
        if option.as_deref() == Some("--snapshots") {
            ui::snapshots();
            return;
        }
        #[cfg(debug_assertions)]
        if option.as_deref() == Some("--check-capture") {
            if let Err(e) = ui::check_capture() {
                eprintln!("Preview check: {e}");
                std::process::exit(1)
            }
            return;
        }
        let path = home();
        fs::create_dir_all(&path).expect("TenBar settings directory");
        let restart = option.as_deref() == Some("--relaunch");
        let Ok((lock, receipt)) = update::instance(&path.join("instance.lock"), restart) else {
            eprintln!("TenBar の起動ロックを開けませんでした");
            return;
        };
        if !power::acquire(&lock, restart) {
            return;
        }
        let _network = status::Monitor::start();
        keys::init();
        let mut bar = Bar::new(path.join("settings.json"), false);
        if restart {
            // --updated and --restored both carry a handoff receipt.
            let from_setup = receipt.is_none()
                && std::env::args_os()
                    .nth(2)
                    .is_some_and(|arg| arg == power::SETUP_RESTART);
            bar.setup.startup.relaunched(from_setup);
        }
        bar.bar.observe();
        bar.run();
        bar.updates.start(lock, receipt);
        STATE.with_borrow_mut(|s| *s = Some(bar));
        let block = block2::RcBlock::new(|_e: *mut AnyObject| dispatch(Event::Outside));
        let _monitor: Option<mac::Id> = msg_send![class!(NSEvent),addGlobalMonitorForEventsMatchingMask:((1usize<<1)|(1<<3)|(1<<25)),handler:&*block];
        let _: () = msg_send![&*app, run];
    })
}
