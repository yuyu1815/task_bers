//! Scripted, in-memory HAL. No test registers an actual callback, opens a
//! device, plays sound, creates a tap or touches the user's permission state.
use super::*;
use crate::sound::{
    hal::{Result, Tap},
    render::Client,
};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
};

const KEY: &str = "com.apple.Music";
const OWN: u32 = 17;

fn output(id: u32, uid: &str) -> Device {
    Device {
        id,
        uid: uid.into(),
        rate: Some(48_000.),
    }
}

struct Fake {
    clock: Cell<Instant>,
    current: RefCell<Option<Device>>,
    connected: Cell<bool>,
    groups: RefCell<Option<Vec<Group>>>,
    log: RefCell<Vec<String>>,
    callbacks: RefCell<BTreeMap<u32, NonNull<Client>>>,
    active: RefCell<Vec<u32>>,
    activities: Rc<RefCell<Vec<bool>>>,
    taps: RefCell<Vec<u32>>,
    next: Cell<u32>,
    fail: Cell<&'static str>,
    pending: Cell<u8>,
    slow: Cell<Duration>,
    slow_tap: Cell<Duration>,
    invalid: Cell<bool>,
    closing: Cell<bool>,
}
impl Fake {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            clock: Cell::new(Instant::now()),
            current: RefCell::new(Some(output(1, "speakers"))),
            connected: Cell::new(true),
            groups: RefCell::new(Some(vec![Group {
                source: Source {
                    key: KEY.into(),
                    name: "Music".into(),
                    path: "/Music.app".into(),
                },
                playback: Playback::Playing,
                has_output: true,
                objects: vec![23],
            }])),
            log: RefCell::default(),
            callbacks: RefCell::default(),
            active: RefCell::default(),
            activities: Rc::default(),
            taps: RefCell::default(),
            next: Cell::new(10),
            fail: Cell::new(""),
            pending: Cell::new(0),
            slow: Cell::new(Duration::ZERO),
            slow_tap: Cell::default(),
            invalid: Cell::new(false),
            closing: Cell::new(false),
        })
    }

    fn advance(&self, ms: u64) {
        self.wait(Duration::from_millis(ms));
    }
    fn log(&self, item: String) {
        assert!(self.valid(), "touched obsolete HAL ID: {item}");
        self.log.borrow_mut().push(item);
    }
    fn step(&self, op: &str, id: u32) -> Result<()> {
        self.log(format!("{op} {id}"));
        if self.fail.get() == op {
            Err(hal::FAILED)
        } else {
            Ok(())
        }
    }
    fn take(&self) -> Vec<String> {
        self.log.take()
    }
    fn assert_clean(&self) {
        assert_ne!(
            self.activities.borrow().last(),
            Some(&true),
            "App Nap activity left behind"
        );
        assert!(
            self.callbacks.borrow().is_empty(),
            "registered IOProc left behind"
        );
        assert!(
            self.active.borrow().is_empty(),
            "running IOProc left behind"
        );
        assert!(
            self.taps.borrow().is_empty(),
            "muting or listening tap left behind"
        );
    }
    fn change(&self, modify: impl FnOnce(&mut Group)) {
        modify(&mut self.groups.borrow_mut().as_mut().unwrap()[0]);
    }
    fn frame(&self, value: f32) -> [f32; 4] {
        self.frame_for(*self.active.borrow().last().unwrap(), value)
    }
    fn frame_for(&self, device: u32, value: f32) -> [f32; 4] {
        assert!(self.active.borrow().contains(&device));
        // Mirrors the flexible two-buffer list: unused headset microphone, tap.
        #[repr(C)]
        struct Input {
            count: u32,
            buffers: [AudioBuffer; 2],
        }
        let mut src = [value; 4];
        let mut out = [5.; 4];
        let mut input = Input {
            count: 2,
            buffers: [
                AudioBuffer {
                    mData: std::ptr::null_mut(),
                    mNumberChannels: 1,
                    mDataByteSize: 0,
                },
                AudioBuffer {
                    mData: src.as_mut_ptr().cast(),
                    mNumberChannels: 2,
                    mDataByteSize: 16,
                },
            ],
        };
        let mut output = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mData: out.as_mut_ptr().cast(),
                mNumberChannels: 2,
                mDataByteSize: 16,
            }],
        };
        let mut client = self.callbacks.borrow()[&device];
        unsafe {
            client
                .as_mut()
                .process(NonNull::from(&mut input).cast(), NonNull::from(&mut output));
        }
        out
    }
}
struct Activity(Rc<RefCell<Vec<bool>>>);
impl Drop for Activity {
    fn drop(&mut self) {
        self.0.borrow_mut().push(false);
    }
}
impl Hal for Fake {
    type Proc = u32;
    type Activity = Activity;
    fn begin_activity(&self) -> Activity {
        self.activities.borrow_mut().push(true);
        Activity(self.activities.clone())
    }
    fn now(&self) -> Instant {
        self.clock.get()
    }
    fn wait(&self, d: Duration) {
        self.clock.set(self.clock.get() + d);
    }
    fn valid(&self) -> bool {
        !self.invalid.get()
    }
    fn closing(&self) -> bool {
        self.closing.get()
    }
    fn output(&self) -> Option<Device> {
        self.current.borrow().clone()
    }
    fn connected(&self, _: &Device) -> bool {
        self.connected.get()
    }
    fn groups(&self) -> Option<Vec<Group>> {
        self.groups.borrow().clone()
    }
    fn own_process(&self) -> Result<u32> {
        Ok(OWN)
    }
    fn create_tap(&self, objects: &[u32], muted: bool) -> Result<Tap> {
        self.wait(self.slow_tap.take());
        let id = self.next.get();
        self.next.set(id + 1);
        self.log(format!("tap {id} {objects:?} muted={muted}"));
        if self.fail.get() == "denied" {
            return Err(hal::Error::Denied);
        }
        if self.fail.get() == "tap" {
            return Err(hal::FAILED);
        }
        self.taps.borrow_mut().push(id);
        Ok(Tap {
            id,
            uuid: format!("uuid-{id}"),
        })
    }
    fn retarget(&self, tap: &Tap, objects: &[u32], muted: bool) -> Result<()> {
        self.log(format!("tdsc {} {objects:?} muted={muted}", tap.id));
        if self.fail.get() == "tdsc" {
            Err(hal::FAILED)
        } else {
            Ok(())
        }
    }
    fn create_aggregate(&self, device: &Device, tap: &Tap) -> Result<u32> {
        assert_eq!(tap.uuid, format!("uuid-{}", tap.id));
        self.log(format!("aggregate {} {}", tap.id, device.uid));
        if self.fail.get() == "aggregate" {
            return Err(hal::FAILED);
        }
        Ok(tap.id + 100)
    }
    fn set_frames(&self, device: u32, count: u32) -> Result<()> {
        assert_eq!(count, 256);
        self.step("frames", device)
    }
    fn inputs(&self, device: u32, needs_tap: bool) -> Option<usize> {
        if !needs_tap {
            return (self.fail.get() != "device inputs").then_some(1);
        }
        self.step("streams", device).ok()?;
        if self.pending.get() > 0 {
            self.pending.set(self.pending.get() - 1);
            return Some(1); // The sub-tap exists, but only the mic has a stream.
        }
        Some(2)
    }
    fn float_output(&self, _: u32) -> bool {
        self.fail.get() != "format"
    }
    unsafe fn register(&self, device: u32, client: NonNull<Client>) -> Result<Self::Proc> {
        self.step("register", device)?;
        assert!(self.callbacks.borrow_mut().insert(device, client).is_none());
        Ok(device)
    }
    fn select_inputs(&self, device: u32, id: u32, inputs: usize, tap: Option<usize>) -> Result<()> {
        assert_eq!(id, device);
        if device < 100 {
            assert_eq!((inputs, tap), (1, None));
        } else {
            assert_eq!((inputs, tap), (2, Some(1)));
        }
        self.step("mask", device)
    }
    fn start(&self, device: u32, _: u32) -> Result<()> {
        self.wait(self.slow.take());
        if self.fail.get() == "start denied" {
            return Err(hal::Error::Denied);
        }
        self.step("start", device)?;
        self.active.borrow_mut().push(device);
        Ok(())
    }
    fn stop(&self, device: u32, _: u32) -> Result<()> {
        self.active.borrow_mut().retain(|id| *id != device);
        self.step("stop", device)
    }
    fn unregister(&self, device: u32, _: u32) -> Result<()> {
        assert!(self.callbacks.borrow_mut().remove(&device).is_some());
        self.step("unregister", device)
    }
    fn destroy_aggregate(&self, device: u32) -> Result<()> {
        self.step("destroy aggregate", device)
    }
    fn destroy_tap(&self, tap: &Tap) -> Result<()> {
        if let Err(e) = self.step("destroy tap", tap.id) {
            self.fail.set("");
            return Err(e);
        }
        self.taps.borrow_mut().retain(|id| *id != tap.id);
        Ok(())
    }
}

fn change(key: &str, level: Level) -> Commands {
    Commands {
        edits: BTreeMap::from([(key.into(), level)]),
        ..Default::default()
    }
}

fn visible(hal: &Rc<Fake>) -> Manager<Fake> {
    let mut state = Manager::new(hal.clone(), BTreeMap::new(), false);
    state.apply(Commands {
        visible: Some(true),
        ..Default::default()
    });
    state
}

fn allowed(hal: &Rc<Fake>) -> Manager<Fake> {
    let mut state = visible(hal);
    state.apply(Commands {
        check: true,
        ..Default::default()
    });
    assert_eq!(state.tick().permission, Permission::Checking);
    assert_eq!(hal.frame(0.00001), [0.; 4]);
    assert_eq!(state.tick().permission, Permission::Allowed);
    hal.assert_clean();
    hal.take();
    state
}

fn playing(hal: &Rc<Fake>) -> Manager<Fake> {
    let mut state = allowed(hal);
    state.apply(change(KEY, Level::new(50)));
    state.tick();
    hal.take();
    state
}

#[test]
fn unused_or_unverified_settings_cannot_start_io_at_launch_or_panel_open() {
    let hal = Fake::new();
    for levels in [
        BTreeMap::new(),
        BTreeMap::from([(KEY.into(), Level::new(35))]),
    ] {
        let mut state = Manager::new(hal.clone(), levels, false);
        assert_eq!(state.tick().permission, Permission::Unknown);
        assert_eq!(state.delay(), None);
        state.apply(Commands {
            visible: Some(true),
            ..Default::default()
        });
        assert_eq!(state.tick().rows.len(), 1);
        assert_eq!(state.delay(), Some(REFRESH));
        state.apply(change(KEY, Level::new(100)));
        state.tick();
        assert!(hal.take().is_empty());
        hal.assert_clean();
    }
}

#[test]
fn only_a_nonzero_self_sample_can_unlock_muting_and_restore_saved_values() {
    let hal = Fake::new();
    let mut state = Manager::new(
        hal.clone(),
        BTreeMap::from([(KEY.into(), Level::new(50))]),
        true,
    );
    assert_eq!(state.tick().permission, Permission::Checking);
    assert_eq!(
        hal.take(),
        [
            "register 1",
            "mask 1",
            "start 1",
            "tap 10 [17] muted=false",
            "aggregate 10 speakers",
            "frames 110",
            "streams 110",
            "register 110",
            "mask 110",
            "start 110",
        ]
    );
    for _ in 0..3 {
        assert_eq!(hal.frame(0.), [0.; 4]);
        hal.advance(1000);
        assert_eq!(state.tick().permission, Permission::Checking);
        assert!(hal.take().is_empty());
    }
    assert_eq!(hal.frame(0.00001), [0.; 4]);
    assert_eq!(state.tick().permission, Permission::Allowed);
    assert_eq!(
        hal.take(),
        [
            "stop 110",
            "unregister 110",
            "destroy aggregate 110",
            "destroy tap 10",
            "stop 1",
            "unregister 1",
            "tap 11 [23] muted=true",
            "aggregate 11 speakers",
            "frames 111",
            "streams 111",
            "register 111",
            "mask 111",
            "start 111",
        ]
    );
    assert_eq!(hal.frame(1.), [0.25; 4]);
    drop(state);
    assert_eq!(
        hal.take(),
        [
            "stop 111",
            "unregister 111",
            "destroy aggregate 111",
            "destroy tap 11"
        ]
    );
    hal.assert_clean();
}

#[test]
fn synthetic_diagnostic_uses_only_the_self_listener_and_keeps_the_expected_rms() {
    let hal = Fake::new();
    let mut probe = Probe::diagnostic();
    probe.request(hal.now());
    let device = hal.output();
    probe.poll(&hal, device.as_ref());
    // Feed the signal IOProc's in-memory samples straight into the fake tap.
    // Nothing here opens an output, executes the CLI or reads real audio.
    for _ in 0..256 {
        let samples = hal.frame_for(1, 0.);
        assert_eq!(hal.frame_for(110, samples[2]), [0.; 4]);
    }
    probe.poll(&hal, device.as_ref());
    let report = probe.diagnostic_result().unwrap();
    assert!(report.contains("100% RMS=0.000707"));
    assert!(report.contains(" 50% RMS=0.000176"));
    assert!(report.contains("  0% RMS=0.000000000"));
    assert!(!hal.take().iter().any(|e| e.ends_with("muted=true")));
    hal.assert_clean();
}

#[test]
fn denial_rebuilds_only_the_self_probe_then_waits_for_explicit_retry() {
    let hal = Fake::new();
    let mut state = visible(&hal);
    state.apply(change(KEY, Level::new(100).toggled()));
    for _ in 0..6 {
        assert_eq!(state.tick().permission, Permission::Checking);
        hal.advance(5000);
    }
    assert_eq!(state.tick().permission, Permission::Blocked);
    hal.assert_clean();
    let log = hal.take();
    assert_eq!(
        log.iter()
            .filter(|x| x.ends_with("[17] muted=false"))
            .count(),
        6
    );
    assert!(!log.iter().any(|x| x.ends_with("muted=true")));
    hal.advance(60000);
    state.tick();
    assert!(hal.take().is_empty());
    state.apply(Commands {
        check: true,
        ..Default::default()
    });
    assert_eq!(state.tick().permission, Permission::Checking);
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    assert_eq!(hal.frame(1.), [0.; 4]);
    drop(state);
    hal.assert_clean();
}

#[test]
fn blocked_checks_retry_once_per_edit_or_device_change_even_with_the_panel_closed() {
    let hal = Fake::new();
    let mut state = Manager::new(hal.clone(), BTreeMap::new(), false);
    hal.fail.set("denied");
    for attempt in 0..4 {
        match attempt {
            0 => state.apply(change(KEY, Level::new(50))),
            1 => state.apply(change(KEY, Level::new(30))),
            2 => {
                hal.current.replace(Some(output(1, "usb")));
            }
            _ => {
                hal.current.take();
                state.tick();
                hal.current.replace(Some(output(1, "usb")));
            }
        }
        assert_eq!(state.tick().permission, Permission::Blocked);
        hal.advance(60_000);
        assert_eq!(state.tick().permission, Permission::Blocked);
        assert_eq!(
            hal.take()
                .iter()
                .filter(|e| e.ends_with("[17] muted=false"))
                .count(),
            1
        );
        hal.assert_clean();
    }
    hal.fail.set("");
    hal.current.replace(Some(output(2, "hdmi")));
    assert_eq!(state.tick().permission, Permission::Checking);
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    assert_eq!(hal.frame(1.), [0.09; 4]);
}

#[test]
fn blocked_explicit_checks_watch_device_changes_without_needing_an_app_slider() {
    let hal = Fake::new();
    let mut state = Manager::new(hal.clone(), BTreeMap::new(), false);
    state.apply(Commands {
        check: true,
        ..Default::default()
    });
    hal.fail.set("start denied");
    assert_eq!(state.tick().permission, Permission::Blocked);
    hal.assert_clean();
    hal.fail.set("");
    hal.current.borrow_mut().as_mut().unwrap().rate = Some(44_100.);
    assert_eq!(state.tick().permission, Permission::Blocked);
    hal.current.replace(Some(output(2, "usb")));
    assert_eq!(state.tick().permission, Permission::Checking);
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    hal.assert_clean();
}

#[test]
fn a_failed_device_step_reports_its_cause_even_after_a_slow_start() {
    for (failure, reason) in [
        ("tap", "音声入力を作れません"),
        ("aggregate", "出力機器を準備できません"),
        ("streams", "音声入力を確認できません"),
        ("start", "音声機器を開始できません"),
        ("format", "出力形式を確認してください"),
    ] {
        let hal = Fake::new();
        let mut state = visible(&hal);
        hal.fail.set(failure);
        hal.slow.set(Duration::from_secs(1));
        state.apply(change(KEY, Level::new(50)));
        let view = state.tick();
        assert_eq!(view.permission, Permission::Unknown);
        assert_eq!(view.problem, Some(reason));
        assert_eq!(view.rows.len(), 1);
        assert!(state.probe.pending());
        hal.assert_clean();
    }
}

#[test]
fn device_failures_back_off_without_turning_a_saved_permission_into_a_denial() {
    let hal = Fake::new();
    let mut state = Manager::new(
        hal.clone(),
        BTreeMap::from([(KEY.into(), Level::new(50))]),
        true,
    );
    hal.fail.set("aggregate");
    for seconds in [1, 2, 4, 8, 16, 32, 60, 60] {
        let view = state.tick();
        assert_eq!(view.permission, Permission::Unknown);
        assert!(view.problem.is_some());
        assert_eq!(state.delay(), Some(Duration::from_secs(seconds)));
        assert!(hal.take().iter().any(|e| e.starts_with("aggregate ")));
        hal.assert_clean();
        hal.advance(seconds * 1000 - 1);
        // A transient sample-rate read failure is not a new device.
        hal.current.borrow_mut().as_mut().unwrap().rate = None;
        assert_eq!(state.tick().permission, Permission::Unknown);
        assert!(hal.take().is_empty());
        hal.current.borrow_mut().as_mut().unwrap().rate = Some(48_000.);
        hal.advance(1);
    }
    hal.fail.set("");
    assert_eq!(state.tick().permission, Permission::Checking);
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    assert_eq!(hal.frame(1.), [0.25; 4]);
}

#[test]
fn waiting_for_the_tap_stream_does_not_count_as_a_permission_prompt() {
    let hal = Fake::new();
    hal.pending.set(2);
    hal.slow.set(Duration::from_millis(300));
    let mut state = visible(&hal);
    state.apply(change(KEY, Level::new(25)));
    let before = hal.now();
    state.tick();
    assert_eq!(hal.now() - before, Duration::from_millis(1100));
    hal.advance(4000);
    assert_eq!(state.tick().permission, Permission::Checking);
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    drop(state);
    hal.assert_clean();
}

#[test]
fn slow_permission_prompt_shortens_the_remaining_wait_to_four_seconds() {
    for tap in [false, true] {
        let hal = Fake::new();
        let delay = if tap { &hal.slow_tap } else { &hal.slow };
        delay.set(Duration::from_secs(1));
        let mut state = visible(&hal);
        state.apply(change(KEY, Level::new(25)));
        state.tick();
        hal.advance(3999);
        assert_eq!(state.tick().permission, Permission::Checking);
        hal.advance(1);
        assert_eq!(state.tick().permission, Permission::Blocked);
        assert!(!hal.take().iter().any(|event| event.ends_with("muted=true")));
        hal.assert_clean();
    }
}

#[test]
fn changing_output_during_permission_check_rejects_the_old_signal() {
    let hal = Fake::new();
    let mut state = visible(&hal);
    state.apply(change(KEY, Level::new(20)));
    state.tick();
    hal.frame(0.00001);
    hal.current.replace(Some(output(2, "usb")));
    assert_eq!(state.tick().permission, Permission::Checking);
    let log = hal.take();
    assert!(log.contains(&"aggregate 11 usb".into()));
    assert!(!log.iter().any(|x| x.ends_with("muted=true")));
    state.apply(Commands {
        reset: true,
        ..Default::default()
    });
    state.tick();
    hal.assert_clean();
}

#[test]
fn ten_seconds_of_zero_input_rechecks_only_self_and_revocation_releases_all_routes() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    add_browser(&hal, &mut state);
    state.tick();
    state.visible = false;
    hal.take();
    for _ in 0..39 {
        hal.advance(250);
        hal.frame_for(111, 0.);
        hal.frame_for(112, 0.);
        assert_eq!(state.tick().permission, Permission::Allowed);
    }
    assert!(hal.take().is_empty());
    hal.advance(250);
    hal.frame_for(111, 0.);
    hal.frame_for(112, 0.);
    assert_eq!(state.tick().permission, Permission::Checking);
    assert_eq!(
        hal.take()
            .iter()
            .filter(|e| e.starts_with("tap "))
            .collect::<Vec<_>>(),
        ["tap 13 [17] muted=false"]
    );
    for _ in 0..119 {
        hal.advance(250);
        assert_eq!(hal.frame_for(111, 1.), [0.25; 4]);
        assert_eq!(hal.frame_for(112, 1.), [0.0625; 4]);
        hal.frame(0.);
        assert_eq!(state.tick().permission, Permission::Checking);
    }
    hal.advance(250);
    assert_eq!(state.tick().permission, Permission::Blocked);
    hal.assert_clean();
    assert_eq!(state.delay(), None);
    assert_eq!(state.levels.len(), 2);
}

#[test]
fn failed_background_checks_continue_playback_and_end_when_the_last_app_is_gone() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    hal.fail.set("aggregate");
    hal.advance(10_000);
    hal.frame(0.);
    let view = state.tick();
    assert_eq!(view.permission, Permission::Unknown);
    assert!(view.problem.is_some());
    assert_eq!(*hal.taps.borrow(), [11]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    hal.fail.set("");
    hal.advance(1000);
    assert_eq!(state.tick().permission, Permission::Checking);
    assert_eq!(hal.frame_for(111, 1.), [0.25; 4]);
    hal.groups.take();
    let view = state.tick();
    assert_eq!(view.permission, Permission::Allowed);
    assert!(view.problem.is_some());
    assert!(!state.probe.pending());
    hal.assert_clean();
}

#[test]
fn silent_clients_back_off_to_five_minutes_and_restart_at_ten_seconds_after_input() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    for wait in [10, 20, 40, 80, 160, 300, 300] {
        hal.advance(wait * 1000 - 1);
        hal.frame_for(111, 0.);
        assert_eq!(state.tick().permission, Permission::Allowed);
        hal.advance(1);
        hal.frame_for(111, 0.);
        assert_eq!(state.tick().permission, Permission::Checking);
        hal.frame(0.00001);
        assert_eq!(state.tick().permission, Permission::Allowed);
    }
    hal.frame_for(111, 1.);
    state.tick();
    hal.advance(10_000);
    hal.frame_for(111, 0.);
    hal.fail.set("denied");
    assert_eq!(state.tick().permission, Permission::Blocked);
    hal.assert_clean();
}

#[test]
fn silent_playback_and_mute_survive_indefinitely_without_blocking_updates() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    state.visible = false;
    let can_update = |view: Snapshot| {
        crate::update::Activity {
            audio_adjusted: view.recent(hal.now()),
            ..Default::default()
        }
        .can_install(Duration::from_secs(180), Duration::ZERO)
    };
    let mut checks = vec![];
    for i in 1..=240 {
        hal.frame_for(111, 0.);
        hal.advance(250);
        let view = state.tick();
        if view.permission == Permission::Checking {
            checks.push(i * 250);
            hal.frame(0.00001);
            assert_eq!(state.tick().permission, Permission::Allowed);
        }
        assert!(can_update(view));
    }
    assert_eq!(checks, [10_000, 30_000]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    assert!(!can_update(state.tick()));
    state.apply(change(KEY, Level::new(50).toggled()));
    for i in 1..=40 {
        hal.frame_for(111, 0.);
        hal.advance(250);
        assert_eq!(can_update(state.tick()), i == 40);
    }
    assert_eq!(state.tick().permission, Permission::Checking);
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    assert_eq!(hal.frame(1.), [0.; 4]);
    assert!(!can_update(state.tick())); // recent input, even if deliberately muted
    assert!(
        !hal.take()
            .iter()
            .any(|e| e == "stop 111" || e == "destroy tap 11")
    );
    state.apply(Commands {
        reset: true,
        ..Default::default()
    });
    assert!(can_update(state.tick()));
    assert!(state.levels.is_empty());
    assert_eq!(state.delay(), None);
    hal.assert_clean();
}

#[test]
fn paused_client_keeps_tap_stops_only_io_and_resumes_at_its_saved_gain() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    hal.change(|g| g.playback = Playback::Stopped);
    assert_eq!(state.tick().rows.len(), 1);
    hal.advance(4999);
    state.tick();
    assert!(hal.take().is_empty());
    hal.advance(1);
    state.tick();
    assert_eq!(hal.take(), ["stop 111"]);
    hal.advance(60000);
    assert_eq!(state.tick().rows.len(), 1);
    assert!(hal.take().is_empty());
    hal.change(|g| g.playback = Playback::Playing);
    state.tick();
    assert_eq!(hal.take(), ["streams 111", "start 111"]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    state.apply(change(KEY, Level::new(100)));
    state.tick();
    hal.advance(1999);
    state.tick();
    assert!(hal.take().is_empty());
    hal.advance(1);
    state.tick();
    hal.assert_clean();
    state.apply(change(KEY, Level::default()));
    state.tick();
    hal.assert_clean();
}

#[test]
fn failed_resume_keeps_only_the_mute_until_recovery_or_the_last_attempt() {
    for recover in [false, true] {
        let hal = Fake::new();
        let mut state = playing(&hal);
        hal.change(|g| g.playback = Playback::Stopped);
        state.tick();
        hal.advance(5000);
        state.tick();
        hal.take();
        hal.change(|g| g.playback = Playback::Playing);
        if recover {
            hal.pending.set(1); // Only the mic is present when resuming.
        } else {
            hal.fail.set("start");
        }
        assert!(state.tick().rows[0].1.is_some());
        assert_eq!(*hal.taps.borrow(), [11]);
        assert!(hal.callbacks.borrow().is_empty());
        if recover {
            assert!(!hal.take().iter().any(|e| e.starts_with("start ")));
            hal.advance(400);
            assert!(state.tick().rows[0].1.is_none());
            assert_eq!(hal.frame(1.), [0.25; 4]);
            assert_eq!(*hal.taps.borrow(), [12]);
        } else {
            hal.advance(400);
            state.tick();
            assert_eq!(*hal.taps.borrow(), [11]);
            hal.advance(400);
            assert!(state.tick().rows[0].1.is_some());
            hal.assert_clean();
        }
        drop(state);
        hal.assert_clean();
    }
}

#[test]
fn retarget_in_place_or_start_replacement_before_retiring_old_route() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    hal.change(|g| g.objects.push(91));
    state.tick();
    assert_eq!(hal.take(), ["tdsc 11 [23, 91] muted=true"]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    hal.fail.set("tdsc");
    hal.change(|g| {
        g.objects.remove(0);
    });
    state.tick();
    assert_eq!(
        hal.take(),
        [
            "tdsc 11 [91] muted=true",
            "tap 12 [91] muted=true",
            "aggregate 12 speakers",
            "frames 112",
            "streams 112",
            "register 112",
            "mask 112",
            "start 112",
            "stop 111",
            "unregister 111",
            "destroy aggregate 111",
            "destroy tap 11",
        ]
    );
    assert_eq!(hal.frame(1.), [0.25; 4]);
    let groups = hal.groups.replace(Some(vec![]));
    assert!(state.tick().rows.is_empty());
    hal.assert_clean();
    hal.groups.replace(groups);
    state.tick();
    assert_eq!(hal.frame(1.), [0.25; 4]);
}

#[test]
fn attenuated_apps_follow_the_system_default_output() {
    let hal = Fake::new();
    let mut state = allowed(&hal);
    state.apply(change(KEY, Level::new(50)));
    for device in [output(1, "speakers"), output(2, "headset")] {
        hal.current.replace(Some(device.clone()));
        state.tick();
        let events = hal.take();
        assert!(
            events
                .iter()
                .any(|e| e.starts_with("aggregate ") && e.ends_with(&device.uid))
        );
        assert_eq!(hal.frame(1.), [0.25; 4]);
        assert_eq!(hal.active.borrow().len(), 1);
    }
}

#[test]
fn unplug_reused_ids_rate_change_and_wake_all_rebuild() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    for (i, next) in [
        output(2, "speakers"),
        output(2, "hdmi"),
        Device {
            rate: Some(44_100.),
            ..output(2, "hdmi")
        },
    ]
    .into_iter()
    .enumerate()
    {
        hal.connected.set(i != 1);
        hal.current.replace(Some(next));
        state.tick();
        let events = hal.take();
        let start = events.iter().position(|e| e.starts_with("start ")).unwrap();
        let stop = events.iter().position(|e| e.starts_with("stop ")).unwrap();
        assert_eq!(start < stop, i != 1);
        assert_eq!(hal.frame(1.), [0.25; 4]);
    }
    state.apply(Commands {
        wake: true,
        ..Default::default()
    });
    hal.advance(999);
    state.tick();
    assert!(hal.take().is_empty());
    hal.advance(1);
    state.tick();
    assert!(hal.take().iter().any(|e| e.starts_with("start ")));
    hal.current.replace(None);
    assert_eq!(state.tick().rows.len(), 1);
    assert!(hal.callbacks.borrow().is_empty());
    assert_eq!(hal.taps.borrow().len(), 1);
    hal.advance(4000);
    assert!(state.tick().rows[0].1.is_some());
    hal.assert_clean();
}

#[test]
fn no_output_has_a_fixed_deadline_and_reconnection_on_the_same_device_restores_mute() {
    for outage in [3999, 4000, 60_000] {
        let hal = Fake::new();
        let mut state = playing(&hal);
        state.visible = false;
        state.apply(change(KEY, Level::new(50).toggled()));
        let speaker = hal.current.take();
        let groups = hal.groups.take();
        state.tick();
        assert_eq!(*hal.taps.borrow(), [11]);
        assert!(hal.callbacks.borrow().is_empty());
        assert!(state.delay().is_some());
        hal.advance(outage);
        state.tick();
        if outage < 4000 {
            assert_eq!(*hal.taps.borrow(), [11]);
            assert_eq!(state.delay(), Some(Duration::from_millis(1)));
        } else {
            hal.assert_clean();
        }
        hal.groups.replace(groups);
        hal.current.replace(speaker);
        state.tick();
        assert_eq!(hal.frame(1.), [0.; 4]);
        drop(state);
        hal.assert_clean();
    }
}

#[test]
fn a_replug_on_the_first_tick_after_the_deadline_gets_a_fresh_route() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    state.visible = false;
    let speaker = hal.current.take();
    state.tick();
    hal.advance(60_000);
    hal.current.replace(speaker);
    state.tick();
    assert_eq!(*hal.taps.borrow(), [12]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    drop(state);
    hal.assert_clean();
}

#[test]
fn returning_to_a_still_working_output_cancels_only_the_pending_replacement() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    let speaker = hal.current.replace(Some(output(2, "usb")));
    hal.pending.set(2);
    state.tick();
    assert_eq!(*hal.taps.borrow(), [11, 12]);
    hal.current.replace(speaker);
    assert!(state.tick().rows[0].1.is_none());
    assert_eq!(*hal.taps.borrow(), [11]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    assert!(!hal.take().iter().any(|e| e == "stop 111"));
}

#[test]
fn flapping_outputs_and_missing_process_lists_do_not_extend_the_mute_limit() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    hal.connected.set(false);
    hal.fail.set("streams");
    for id in 2..10 {
        hal.current.replace(Some(output(id, "usb")));
        state.tick();
        assert!(hal.taps.borrow().contains(&11));
        hal.advance(500);
    }
    let groups = hal.groups.take();
    assert!(state.tick().problem.is_some());
    hal.assert_clean();
    hal.groups.replace(groups);
    state.tick();
    hal.assert_clean();
}

#[test]
fn stale_ids_are_abandoned_after_a_service_restart_during_probe_or_playback() {
    for probing in [true, false] {
        let hal = Fake::new();
        let mut state = if probing {
            visible(&hal)
        } else {
            playing(&hal)
        };
        state.apply(change(KEY, Level::new(50)));
        state.tick();
        hal.take();
        hal.invalid.set(true);
        drop(state);
        assert!(hal.take().is_empty());
    }
}

#[test]
fn exactly_three_stalled_callbacks_restore_the_original_output() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    for failure in 1..=3 {
        hal.advance(2000);
        let view = state.tick();
        assert_eq!(view.rows[0].1.is_some(), failure == 3);
        assert_eq!(state.slots[KEY].failures, failure);
    }
    hal.assert_clean();
    hal.take();
    hal.advance(60000);
    state.tick();
    assert!(hal.take().is_empty());
    state.apply(change(KEY, Level::new(25)));
    state.tick();
    assert_eq!(hal.frame(1.), [0.0625; 4]);
}

#[test]
fn every_build_failure_unwinds_in_order_and_stops_after_three_attempts() {
    for failure in [
        "tap",
        "aggregate",
        "streams",
        "format",
        "register",
        "mask",
        "start",
    ] {
        let hal = Fake::new();
        let mut state = allowed(&hal);
        hal.fail.set(failure);
        state.apply(change(KEY, Level::new(25)));
        for n in 1..=3 {
            if failure == "streams" {
                for _ in 0..2 {
                    state.tick();
                    assert!(hal.active.borrow().is_empty());
                    hal.advance(400);
                }
            }
            assert!(state.tick().rows[0].1.is_some());
            hal.assert_clean();
            assert_eq!(state.slots[KEY].failures, n);
            let log = hal.take();
            if failure == "mask" {
                assert!(!log.iter().any(|e| e.starts_with("start")));
            }
            if failure == "start" {
                assert!(log[log.len() - 4].starts_with("stop"));
                assert!(log[log.len() - 3].starts_with("unregister"));
                assert!(log[log.len() - 2].starts_with("destroy aggregate"));
                assert!(log[log.len() - 1].starts_with("destroy tap"));
            }
            hal.advance(400);
        }
        state.tick();
        assert!(hal.take().is_empty());
    }
}

#[test]
fn a_microphone_alone_or_an_unknown_input_count_never_starts_playback() {
    for failure in ["mic only", "device inputs"] {
        let hal = Fake::new();
        let mut state = allowed(&hal);
        if failure == "mic only" {
            hal.pending.set(3);
        }
        hal.fail.set(failure);
        state.apply(change(KEY, Level::new(50)));
        for _ in 0..2 {
            state.tick();
            hal.advance(400);
        }
        assert!(state.tick().rows[0].1.is_some());
        assert!(!hal.take().iter().any(|e| e.starts_with("register ")));
        hal.assert_clean();
    }
}

#[test]
fn late_input_streams_and_failed_buffer_size_still_allow_playback() {
    let hal = Fake::new();
    let mut state = allowed(&hal);
    hal.fail.set("frames");
    hal.pending.set(2);
    let before = hal.now();
    state.visible = false;
    state.apply(change(KEY, Level::new(50)));
    for _ in 0..2 {
        state.tick();
        assert!(hal.callbacks.borrow().is_empty());
        assert_eq!(state.delay(), Some(Duration::from_millis(400)));
        hal.advance(400);
    }
    state.tick();
    assert_eq!(hal.now().duration_since(before), Duration::from_millis(800));
    assert_eq!(hal.frame(1.), [0.25; 4]);
    assert_eq!(hal.take().iter().filter(|e| *e == "streams 111").count(), 3);
}

#[test]
fn muting_while_paused_applies_to_the_first_sample_after_resume() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    hal.change(|g| g.playback = Playback::Stopped);
    state.tick();
    hal.advance(5000);
    state.tick();
    assert!(hal.active.borrow().is_empty());
    state.apply(change(KEY, Level::new(50).toggled()));
    state.tick();
    hal.change(|g| g.playback = Playback::Playing);
    state.tick();
    assert_eq!(hal.frame(1.), [0.; 4]);
}

#[test]
fn transient_hal_read_errors_do_not_strand_a_saved_volume_with_the_panel_closed() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    state.visible = false;
    let groups = hal.groups.take();
    assert!(state.tick().problem.is_some());
    hal.assert_clean();
    assert!(state.delay().is_some());
    hal.groups.replace(groups);
    let speaker = hal.current.take();
    state.tick();
    hal.assert_clean();
    assert!(state.delay().is_some());
    hal.current.replace(speaker);
    state.tick();
    assert_eq!(hal.frame(1.), [0.25; 4]);
}

#[test]
fn teardown_keeps_going_and_explicitly_unmutes_if_tap_destruction_fails() {
    for failure in ["stop", "destroy aggregate", "destroy tap"] {
        let hal = Fake::new();
        let state = playing(&hal);
        hal.fail.set(failure);
        drop(state);
        let log = hal.take();
        assert_eq!(
            &log[..4],
            [
                "stop 111",
                "unregister 111",
                "destroy aggregate 111",
                "destroy tap 11"
            ]
        );
        if failure == "destroy tap" {
            assert_eq!(&log[4..], ["tdsc 11 [23] muted=false", "destroy tap 11"]);
        }
        hal.assert_clean();
    }
}

#[test]
fn failed_output_replacement_keeps_the_old_path_then_recovers() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    hal.current.replace(Some(output(2, "headphones")));
    hal.fail.set("start");
    assert!(state.tick().rows[0].1.is_some());
    assert_eq!(*hal.taps.borrow(), [11]);
    assert_eq!(hal.frame(1.), [0.25; 4]);
    hal.fail.set("");
    hal.advance(400);
    assert!(state.tick().rows[0].1.is_none());
    assert_eq!(hal.frame(1.), [0.25; 4]);
    assert_eq!(*hal.taps.borrow(), [13]);
}

#[test]
fn failed_switches_release_every_tap_after_three_attempts_even_if_old_io_advances() {
    for connected in [true, false] {
        let hal = Fake::new();
        let mut state = playing(&hal);
        hal.connected.set(connected);
        hal.current.replace(Some(output(2, "headphones")));
        hal.fail.set("start");
        for _ in 0..2 {
            assert_eq!(state.tick().problem, None);
            assert_eq!(*hal.taps.borrow(), [11]);
            if connected {
                assert_eq!(hal.frame(1.), [0.25; 4]);
            } else {
                assert!(hal.callbacks.borrow().is_empty());
            }
            hal.advance(400);
        }
        let view = state.tick();
        assert_eq!(view.rows[0].1, Some("音声機器を開始できません"));
        assert_eq!(view.problem, Some("一部の音は元の音量に戻りました"));
        hal.assert_clean();
        hal.take();
        hal.advance(60_000);
        assert!(state.tick().rows[0].1.is_some());
        assert!(hal.take().is_empty());
    }
}

#[test]
fn inactive_output_keeps_its_unadjusted_row_without_requesting_permission_or_io() {
    let hal = Fake::new();
    let mut state = visible(&hal);
    for playback in [Playback::Stopped, Playback::Unknown] {
        hal.change(|g| g.playback = playback);
        let view = state.tick();
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.rows[0].0.key, KEY);
        assert_eq!(view.permission, Permission::Unknown);
    }
    hal.change(|g| g.has_output = false);
    assert!(state.tick().rows.is_empty());
    assert!(hal.take().is_empty());
    hal.assert_clean();
}

#[test]
fn saved_running_app_keeps_its_slider_without_a_hal_client() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    state.running = vec![hal.groups().unwrap().remove(0).source];
    assert_eq!(state.tick().rows.len(), 1);
    hal.groups.replace(Some(vec![]));
    let rows = state.tick().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.key, KEY);
    hal.assert_clean();
    state.apply(change(KEY, Level::default()));
    assert!(state.tick().rows.is_empty());
}

#[test]
fn a_blocked_worker_gets_one_wakeup_and_only_the_latest_value_per_app() {
    let shared = Arc::new(Shared::default());
    let (notify, wake) = mpsc::sync_channel(1);
    let (finished, done) = mpsc::channel();
    let mut mixer = Mixer {
        worker: Some(Worker {
            shared: shared.clone(),
            notify,
            done,
        }),
        ..Default::default()
    };
    shared.checking();
    assert!(mixer.updated());
    assert_eq!(mixer.permission(), Permission::Checking);
    assert!(!mixer.updated());
    for v in 0..=90 {
        mixer.set(KEY, Level::new(v));
        mixer.set("chrome", Level::new(100 - v));
    }
    assert_eq!(wake.try_iter().count(), 1);
    assert_eq!(
        shared.take().edits,
        BTreeMap::from([
            (KEY.into(), Level::new(90)),
            ("chrome".into(), Level::new(10))
        ])
    );
    mixer.request_check();
    mixer.set(KEY, Level::new(20));
    mixer.reset();
    let commands = shared.take();
    assert!(commands.reset && commands.edits.is_empty() && !commands.check);
    finished.send(()).unwrap();
    mixer.shutdown();
    assert!(shared.closing.load(Ordering::Acquire));
}

#[test]
fn missing_output_at_startup_is_not_a_denial_and_reconnection_restores_saved_gain() {
    let hal = Fake::new();
    let speaker = hal.current.take();
    let mut state = Manager::new(
        hal.clone(),
        BTreeMap::from([(KEY.into(), Level::new(50))]),
        true,
    );
    for _ in 0..2 {
        assert_eq!(state.tick().permission, Permission::Unknown);
        assert!(state.delay().is_some());
        hal.advance(60000);
    }
    assert!(hal.take().is_empty());
    hal.current.replace(speaker);
    assert_eq!(state.tick().permission, Permission::Checking);
    assert_eq!(state.tick().permission, Permission::Checking);
    assert!(!hal.take().iter().any(|event| event.ends_with("muted=true")));
    hal.frame(0.00001);
    assert_eq!(state.tick().permission, Permission::Allowed);
    assert_eq!(hal.frame(1.), [0.25; 4]);
}

#[test]
fn a_late_probe_restart_cannot_extend_the_thirty_second_deadline() {
    for switched in [false, true] {
        let hal = Fake::new();
        let mut state = visible(&hal);
        state.apply(change(KEY, Level::new(10)));
        state.tick();
        hal.advance(28000);
        if switched {
            hal.current.replace(Some(output(2, "usb")));
        }
        hal.slow.set(Duration::from_secs(1));
        assert_eq!(state.tick().permission, Permission::Checking);
        hal.advance(1000);
        assert_eq!(state.tick().permission, Permission::Blocked);
        assert!(!hal.take().iter().any(|event| event.ends_with("muted=true")));
        hal.assert_clean();
    }
}

#[test]
fn an_unreadable_playback_flag_cannot_park_io_under_a_muting_tap() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    hal.change(|g| g.playback = Playback::Unknown);
    for _ in 0..40 {
        hal.advance(250);
        assert_eq!(hal.frame(1.), [0.25; 4]);
        state.tick();
    }
    assert!(hal.take().is_empty());
}

#[test]
fn returning_to_default_cancels_a_deferred_permission_request() {
    let hal = Fake::new();
    let speaker = hal.current.take();
    let mut state = visible(&hal);
    state.apply(change(KEY, Level::new(50)));
    state.tick();
    state.apply(change(KEY, Level::default()));
    hal.current.replace(speaker);
    for _ in 0..2 {
        assert_eq!(state.tick().permission, Permission::Unknown);
    }
    assert!(hal.take().is_empty());
    hal.assert_clean();
}

fn add_browser(hal: &Fake, state: &mut Manager<Fake>) {
    hal.groups.borrow_mut().as_mut().unwrap().push(Group {
        source: Source {
            key: "browser".into(),
            name: "Safari".into(),
            path: "/Safari.app".into(),
        },
        objects: vec![91],
        playback: Playback::Playing,
        has_output: true,
    });
    state.apply(change("browser", Level::new(25)));
}

#[test]
fn unplug_stops_all_old_io_but_keeps_each_muting_tap_until_its_replacement_starts() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    add_browser(&hal, &mut state);
    state.tick();
    assert_eq!(hal.active.borrow().len(), 2);
    hal.take();
    hal.current.replace(Some(output(2, "hdmi")));
    hal.connected.set(false);
    hal.pending.set(2);
    state.tick();
    assert_eq!(*hal.taps.borrow(), [11, 12, 13, 14]);
    assert!(hal.callbacks.borrow().is_empty());
    hal.advance(400);
    state.tick();
    let log = hal.take();
    let first = log
        .iter()
        .position(|event| event.starts_with("tap "))
        .unwrap();
    assert_eq!(
        log[..first]
            .iter()
            .filter(|event| event.starts_with("destroy aggregate "))
            .count(),
        2,
        "{log:?}"
    );
    for (old, new) in [(11, 113), (12, 114)] {
        let released = log
            .iter()
            .position(|e| e == &format!("destroy tap {old}"))
            .unwrap();
        let playing = log
            .iter()
            .position(|e| e == &format!("start {new}"))
            .unwrap();
        assert!(playing < released, "{log:?}");
    }
    assert_eq!(hal.active.borrow().len(), 2);
    assert_eq!(hal.frame(1.), [0.0625; 4]);
    drop(state);
    hal.assert_clean();
}

#[test]
fn a_late_hal_return_cannot_keep_an_expired_handoff_alive() {
    for pending in [0, 1] {
        let hal = Fake::new();
        let mut state = playing(&hal);
        hal.connected.set(false);
        hal.current.replace(Some(output(2, "usb")));
        hal.slow_tap.set(SWITCH_LIMIT);
        hal.pending.set(pending);
        let view = state.tick();
        assert!(view.rows[0].1.is_some());
        hal.assert_clean();
        state.tick();
        hal.assert_clean();
    }
}

#[test]
fn slow_aggregates_share_the_same_handoff_window_across_apps() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    state.visible = false;
    for id in 1..=6 {
        let key = format!("app{id}");
        hal.groups.borrow_mut().as_mut().unwrap().push(Group {
            source: Source {
                key: key.clone(),
                name: key.clone(),
                path: String::new(),
            },
            objects: vec![id + 40],
            playback: Playback::Playing,
            has_output: true,
        });
        state.apply(change(&key, Level::new(0)));
    }
    state.tick();
    assert_eq!(hal.taps.borrow().len(), 7);
    hal.current.replace(Some(output(2, "hdmi")));
    hal.connected.set(false);
    hal.fail.set("streams");
    let start = hal.now();
    state.tick();
    assert_eq!(
        hal.now(),
        start,
        "waiting for one app must not delay the others"
    );
    assert!(hal.callbacks.borrow().is_empty());
    for _ in 0..7 {
        hal.advance(400);
        state.tick();
        assert!(hal.taps.borrow().len() >= 7);
    }
    hal.advance(400);
    state.tick();
    hal.assert_clean();
    assert!(hal.now() - start <= Duration::from_secs(4));
    assert_eq!(state.delay(), None);
}

#[test]
fn one_activity_covers_all_routes_including_pauses_and_ends_with_the_last_tap() {
    let hal = Fake::new();
    let mut state = allowed(&hal);
    assert!(hal.activities.borrow().is_empty());
    state.apply(change(KEY, Level::new(50)));
    state.tick();
    assert_eq!(*hal.activities.borrow(), [true]);
    hal.change(|g| g.playback = Playback::Stopped);
    state.tick();
    hal.advance(5000);
    state.tick();
    assert!(hal.active.borrow().is_empty());
    assert_eq!(*hal.activities.borrow(), [true]);
    add_browser(&hal, &mut state);
    state.tick();
    state.apply(change(KEY, Level::default()));
    state.tick();
    hal.advance(2000);
    hal.frame(1.);
    state.tick();
    assert_eq!(*hal.activities.borrow(), [true]);
    assert_eq!(hal.taps.borrow().len(), 1);
    state.apply(Commands {
        reset: true,
        ..Default::default()
    });
    state.tick();
    hal.assert_clean();
    assert_eq!(*hal.activities.borrow(), [true, false]);
    state.apply(change(KEY, Level::new(30)));
    state.tick();
    hal.invalid.set(true);
    drop(state);
    assert_eq!(*hal.activities.borrow(), [true, false, true, false]);
}

#[test]
fn one_failing_app_cannot_disrupt_a_healthy_route_or_remove_its_slider() {
    let hal = Fake::new();
    let mut state = playing(&hal);
    add_browser(&hal, &mut state);
    hal.fail.set("start");
    for _ in 0..3 {
        let view = state.tick();
        assert_eq!(view.rows.len(), 2);
        assert!(view.rows[0].1.is_none());
        assert!(view.rows[1].1.is_some());
        assert_eq!(*hal.taps.borrow(), [11]);
        assert_eq!(hal.frame(1.), [0.25; 4]);
        hal.advance(400);
    }
    drop(state);
    hal.assert_clean();
}
