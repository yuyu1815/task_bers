//! Smorza / ProcessTap.swift and PrivateAggregateDevice.swift.
//! Each successful acquisition immediately gains an owner, so a failed build
//! and a normal shutdown release exactly the same resources in reverse order.
use super::{
    hal::{Device, Error, FAILED, Hal, Result, Tap},
    probe::Verified,
    render::{Client, Meters},
};
use std::{
    ptr::NonNull,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

pub(super) const RETRY: Duration = Duration::from_millis(400);
pub(super) const ATTEMPTS: u8 = 3;
const NO_TAP_STREAM: Error = Error::Device("音声入力を確認できません");
const FORMAT: Error = Error::Device("出力形式を確認してください");

// A sub-tap can be listed before its stream exists. This aggregate has one
// device and one stereo mixdown. Only the extra stream belongs to our tap.
fn tap_index(hal: &impl Hal, output: u32, aggregate: u32) -> Option<usize> {
    let device_inputs = hal.inputs(output, false)?;
    let inputs = hal.inputs(aggregate, true)?;
    (inputs == device_inputs.checked_add(1)?).then_some(device_inputs)
}

fn ready(hal: &impl Hal) -> Result<()> {
    if hal.valid() && !hal.closing() {
        Ok(())
    } else {
        Err(FAILED)
    }
}

// Only creating the tap and starting IO can wait for a permission answer.
// In particular the aggregate's stream retry sleeps must never count.
fn timed<T>(hal: &impl Hal, call: impl FnOnce() -> Result<T>) -> Result<(T, Duration)> {
    let start = hal.now();
    let value = call()?;
    Ok((value, hal.now().duration_since(start)))
}

pub(super) struct Io<H: Hal> {
    hal: Rc<H>,
    device: u32,
    id: H::Proc,
    client: Option<NonNull<Client>>,
    pub meters: Arc<Meters>,
    running: bool,
}

impl<H: Hal> Io<H> {
    fn register(
        hal: Rc<H>,
        device: u32,
        client: Client,
        inputs: usize,
        tap: Option<usize>,
    ) -> Result<Self> {
        ready(&*hal)?;
        let meters = client.meters();
        // No Rust reference to Client survives registration. The HAL receives
        // a stable address and is the only user until DestroyIOProcID.
        let client = NonNull::from(Box::leak(Box::new(client)));
        let id = match unsafe { hal.register(device, client) } {
            Ok(id) => id,
            Err(e) => {
                unsafe {
                    drop(Box::from_raw(client.as_ptr()));
                }
                return Err(e.context("音声処理を登録できません"));
            }
        };
        let io = Self {
            hal,
            device,
            id,
            client: Some(client),
            meters,
            running: false,
        };
        ready(&*io.hal)?;
        // Stream usage is per IOProc. Never start with a live microphone if
        // excluding the device's own inputs failed.
        if inputs > usize::from(tap.is_some()) {
            io.hal
                .select_inputs(device, id, inputs, tap)
                .map_err(|e| e.context("音声入力を選択できません"))?;
        }
        Ok(io)
    }

    pub fn signal(hal: Rc<H>, device: &Device, diagnostic: bool) -> Result<(Self, Duration)> {
        ready(&*hal)?;
        if !hal.float_output(device.id) {
            return Err(FORMAT);
        }
        ready(&*hal)?;
        let inputs = hal.inputs(device.id, false).ok_or(NO_TAP_STREAM)?;
        let mut io = Self::register(hal, device.id, Client::signal(diagnostic), inputs, None)?;
        let elapsed = io.start(device)?;
        Ok((io, elapsed))
    }
    fn start(&mut self, output: &Device) -> Result<Duration> {
        if self.running {
            return Ok(Duration::ZERO);
        }
        ready(&*self.hal)?;
        if self.hal.output().as_ref() != Some(output) {
            return Err(FAILED);
        }
        ready(&*self.hal)?;
        self.meters.calls.store(0, Ordering::Relaxed);
        // Stop even a partially successful start on the error path.
        self.running = true;
        let (_, elapsed) = timed(&*self.hal, || self.hal.start(self.device, self.id))
            .map_err(|e| e.context("音声機器を開始できません"))?;
        ready(&*self.hal)?;
        Ok(elapsed)
    }
    fn stop(&mut self) -> Result<()> {
        if self.running && self.hal.valid() {
            self.hal.stop(self.device, self.id)?;
        }
        self.running = false;
        Ok(())
    }
    fn finish(&mut self) -> Option<Box<Client>> {
        let client = self.client.take()?;
        // Even if both stop and unregister fail, silence the check signal.
        self.meters.set(0.);
        let _ = self.stop();
        if self.hal.valid() && self.hal.unregister(self.device, self.id).is_err() {
            // With no confirmation the IOProc has gone, its context could
            // still be in use. Never give the audio thread a dangling pointer.
            return None;
        }
        // After a service restart every old IOProc has already been discarded.
        Some(unsafe { Box::from_raw(client.as_ptr()) })
    }
}
impl<H: Hal> Drop for Io<H> {
    fn drop(&mut self) {
        self.finish();
    }
}

struct Aggregate<H: Hal> {
    hal: Rc<H>,
    tap: Tap,
    id: Option<u32>,
    objects: Vec<u32>,
    muted: bool,
}
impl<H: Hal> Aggregate<H> {
    fn disconnect(&mut self) {
        if self.hal.valid()
            && let Some(id) = self.id.take()
        {
            let _ = self.hal.destroy_aggregate(id);
        }
    }
}
impl<H: Hal> Drop for Aggregate<H> {
    fn drop(&mut self) {
        self.disconnect();
        if self.hal.valid() && self.hal.destroy_tap(&self.tap).is_err() && self.hal.valid() {
            // A failed destroy must not leave a muted process hanging.
            if self.muted {
                let _ = self.hal.retarget(&self.tap, &self.objects, false);
            }
            if self.hal.valid() {
                let _ = self.hal.destroy_tap(&self.tap);
            }
        }
    }
}

// A device may take several polls to add its tap stream. Playback keeps this
// owner between worker ticks so the waits of many apps never add up.
pub(super) struct Pending<H: Hal> {
    aggregate: Aggregate<H>,
    polls: u8,
}

impl<H: Hal> Pending<H> {
    fn new(hal: Rc<H>, output: &Device, objects: &[u32], muted: bool) -> Result<(Self, Duration)> {
        ready(&*hal)?;
        if objects.is_empty() || objects.contains(&0) || hal.output().as_ref() != Some(output) {
            return Err(FAILED);
        }
        ready(&*hal)?;
        let (tap, tap_time) = timed(&*hal, || hal.create_tap(objects, muted))
            .map_err(|e| e.context("音声入力を作れません"))?;
        let mut aggregate = Aggregate {
            hal: hal.clone(),
            tap,
            id: None,
            objects: objects.to_vec(),
            muted,
        };
        ready(&*hal)?;
        let id = hal
            .create_aggregate(output, &aggregate.tap)
            .map_err(|e| e.context("出力機器を準備できません"))?;
        aggregate.id = Some(id);
        ready(&*hal)?;
        let _ = hal.set_frames(id, 256);
        Ok((
            Self {
                aggregate,
                polls: 0,
            },
            tap_time,
        ))
    }

    fn stream(&mut self, output: &Device) -> Result<Option<usize>> {
        let hal = &*self.aggregate.hal;
        ready(hal)?;
        self.polls += 1;
        let index = tap_index(hal, output.id, self.aggregate.id.ok_or(FAILED)?);
        if index.is_none() && self.polls >= ATTEMPTS {
            return Err(NO_TAP_STREAM);
        }
        Ok(index)
    }

    fn start(self, output: &Device, index: usize, client: Client) -> Result<(Route<H>, Duration)> {
        let aggregate = self.aggregate;
        let hal = aggregate.hal.clone();
        let id = aggregate.id.ok_or(FAILED)?;
        ready(&*hal)?;
        if !hal.float_output(id) {
            return Err(FORMAT);
        }
        let mut io = Io::register(hal, id, client, index + 1, Some(index))?;
        let start_time = io.start(output)?;
        Ok((
            Route {
                io,
                aggregate,
                output: output.clone(),
                index,
            },
            start_time,
        ))
    }
}

pub(super) struct Route<H: Hal> {
    // Field drop order matters: stop and destroy the IOProc before its device.
    io: Io<H>,
    aggregate: Aggregate<H>,
    pub output: Device,
    index: usize,
}

impl<H: Hal> Route<H> {
    pub fn playback(
        hal: Rc<H>,
        output: &Device,
        objects: &[u32],
        _permit: Verified,
        gain: f32,
        pending: &mut Option<Pending<H>>,
    ) -> Result<Option<Self>> {
        let mut build = match pending.take() {
            Some(build) => build,
            None => Pending::new(hal, output, objects, true)?.0,
        };
        let Some(index) = build.stream(output)? else {
            *pending = Some(build);
            return Ok(None);
        };
        let (route, _) = build.start(output, index, Client::playback(index, gain))?;
        Ok(Some(route))
    }
    pub fn listen(hal: Rc<H>, output: &Device, diagnostic: bool) -> Result<(Self, Duration)> {
        ready(&*hal)?;
        let own = hal.own_process()?;
        let (mut build, tap_time) = Pending::new(hal.clone(), output, &[own], false)?;
        loop {
            if let Some(index) = build.stream(output)? {
                let (route, start) =
                    build.start(output, index, Client::listener(index, diagnostic))?;
                return Ok((route, tap_time + start));
            }
            hal.wait(RETRY);
        }
    }
    pub fn objects(&self) -> &[u32] {
        &self.aggregate.objects
    }
    // Stop touching a vanished device immediately. The tap has its own
    // lifetime and still suppresses the app's unattenuated output.
    pub fn disconnect(&mut self) {
        self.io.finish();
        self.aggregate.disconnect();
    }
    pub fn detached(&self) -> bool {
        self.aggregate.id.is_none()
    }
    pub fn retarget(&mut self, objects: &[u32]) -> Result<()> {
        let a = &mut self.aggregate;
        ready(&*a.hal)?;
        if objects.is_empty() || objects.contains(&0) {
            return Err(FAILED);
        }
        a.hal.retarget(&a.tap, objects, a.muted)?;
        a.objects = objects.to_vec();
        Ok(())
    }
    pub fn meters(&self) -> &Meters {
        &self.io.meters
    }
    pub fn running(&self) -> bool {
        self.io.running
    }
    pub fn resume(&mut self) -> Result<()> {
        ready(&*self.io.hal)?;
        if self.detached()
            || tap_index(&*self.io.hal, self.output.id, self.io.device) != Some(self.index)
        {
            return Err(NO_TAP_STREAM);
        }
        self.io.start(&self.output).map(|_| ())
    }
    pub fn pause(&mut self) -> Result<()> {
        self.io.stop()
    }
    pub fn finish_check(mut self) -> Option<Vec<f32>> {
        self.io.finish()?.captured()
    }
}
