//! Mac power requests always go through loginwindow's confirmation UI.
//! Restarting TenBar is separate and needs neither Apple events nor a shell.
use crate::mac::{self, Id};
use objc2::{class, msg_send, runtime::AnyObject};
use std::{
    fs::File,
    io,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    Restart,
    ShutDown,
}

impl Dialog {
    fn event(self) -> Id {
        // AERegistry.h: kAEShowRestartDialog and kAEShowShutdownDialog.
        // The immediate events ('rest', 'shut') must never be sent.
        let id = match self {
            Self::Restart => *b"rrst",
            Self::ShutDown => *b"rsdn",
        };
        unsafe {
            let target: Id = msg_send![class!(NSAppleEventDescriptor),
                descriptorWithBundleIdentifier:&*mac::ns("com.apple.loginwindow")];
            msg_send![class!(NSAppleEventDescriptor),
                appleEventWithEventClass: u32::from_be_bytes(*b"aevt"),
                eventID: u32::from_be_bytes(id),
                targetDescriptor: &*target,
                returnID: -1i16,
                transactionID: 0i32]
        }
    }

    pub fn show(self) -> bool {
        unsafe {
            let _: () = msg_send![&*mac::app(), activateIgnoringOtherApps:true];
            let mut error: *mut AnyObject = std::ptr::null_mut();
            // kAENoReply | kAECanInteract. A successful asynchronous send
            // has no reply descriptor. Keep the Mac's UI free to cancel.
            let _: Option<Id> = msg_send![&*self.event(),sendEventWithOptions:0x21usize,
                timeout:2.0f64, error:&mut error];
            error.is_null()
        }
    }
}

pub fn replacement(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    command.arg("--relaunch");
    command
}

pub const SETUP_RESTART: &str = "--setup-restart";

fn relaunch_command(executable: &Path, from_setup: bool) -> Command {
    let mut command = replacement(executable);
    if from_setup {
        command.arg(SETUP_RESTART);
    }
    command
}

pub fn relaunch(from_setup: bool) -> io::Result<()> {
    relaunch_command(&std::env::current_exe()?, from_setup).spawn()?;
    Ok(())
}

/// Normal relaunch waits for the exiting instance to restore its windows.
/// During an update we pass the same locked file description after restoring
/// them, so competing installs remain excluded until the new bar is ready.
pub fn acquire(lock: &File, restarting: bool) -> bool {
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return true,
            Err(std::fs::TryLockError::WouldBlock)
                if restarting && start.elapsed() < Duration::from_secs(5) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => return false,
        }
    }
}

#[test]
fn inspect_only_the_confirmation_events_without_sending_them() {
    objc2::rc::autoreleasepool(|_| {
        type Object = *mut AnyObject;
        class!(NSAppleEventDescriptor)
            .verify_sel::<(usize, f64, *mut Object), Object>(
                objc2::sel!(sendEventWithOptions:timeout:error:),
            )
            .unwrap();
        for (dialog, expected) in [(Dialog::Restart, *b"rrst"), (Dialog::ShutDown, *b"rsdn")] {
            let event = dialog.event();
            let class: u32 = unsafe { msg_send![&*event, eventClass] };
            let id: u32 = unsafe { msg_send![&*event, eventID] };
            assert_eq!(class.to_be_bytes(), *b"aevt");
            assert_eq!(id.to_be_bytes(), expected);
        }
    });
}

#[test]
fn only_the_setup_button_marks_the_child_for_keyboard_focus() {
    let app = Path::new("fake-tenbar");
    for from_setup in [false, true] {
        let command = relaunch_command(app, from_setup);
        let mut args = command.get_args();
        assert_eq!(args.next().unwrap(), "--relaunch");
        assert_eq!(
            args.next().and_then(|arg| arg.to_str()),
            from_setup.then_some(SETUP_RESTART)
        );
        assert!(args.next().is_none());
    }
    // Both update and rollback append their own marker to the same base.
    assert_eq!(replacement(app).get_args().count(), 1);
}

#[test]
fn replacement_waits_for_exit_while_normal_launch_never_waits() {
    let path = std::env::temp_dir().join(format!("tenbar-restart-{}.lock", std::process::id()));
    let old = File::create_new(&path).unwrap();
    let new = File::open(&path).unwrap();
    assert!(acquire(&old, false));
    assert!(!acquire(&new, false));
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(75));
        drop(old);
    });
    assert!(acquire(&new, true));
    release.join().unwrap();
    std::fs::remove_file(path).unwrap();
}
