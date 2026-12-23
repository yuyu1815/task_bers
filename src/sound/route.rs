//! Smorza / ProcessTap.swift and PrivateAggregateDevice.swift.
//! Each successful acquisition immediately gains an owner, so a failed build
//! and a normal shutdown release exactly the same resources in reverse order.
use super::{
    hal::{Device, FAILED, Hal, Result, Tap},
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

fn ready(hal: &impl Hal) -> Result<()> {
    if hal.valid() && !hal.closing() {
        Ok(())
    } else {
        Err(FAILED)
    }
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
                return Err(e);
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
            io.hal.select_inputs(device, id, inputs, tap)?;
        }
        Ok(io)
    }

    pub fn signal(hal: Rc<H>, device: &Device, diagnostic: bool) -> Result<Self> {
        ready(&*hal)?;
        if !hal.float_output(device.id) {
            return Err(FAILED);
        }
        ready(&*hal)?;
        let inputs = hal.inputs(device.id, false).ok_or(FAILED)?;
        let mut io = Self::register(hal, device.id, Client::signal(diagnostic), inputs, None)?;
        io.start(device)?;
        Ok(io)
    }
    fn start(&mut self, output: &Device) -> Result<()> {
        if self.running {
            return Ok(());
        }
        ready(&*self.hal)?;
        if self.hal.output().as_ref() != Some(output) {
            return Err(FAILED);
        }
        ready(&*self.hal)?;
        self.meters.calls.store(0, Ordering::Relaxed);
        // Stop even a partially successful start on the error path.
        self.running = true;
        self.hal.start(self.device, self.id)?;
        ready(&*self.hal)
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
impl<H: Hal> Drop for Aggregate<H> {
    fn drop(&mut self) {
        if self.hal.valid()
            && let Some(id) = self.id
        {
            let _ = self.hal.destroy_aggregate(id);
        }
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

enum Purpose {
    App(Verified, f32),
    Check(bool),
}
pub(super) struct Route<H: Hal> {
    // Field drop order matters: stop and destroy the IOProc before its device.
    io: Io<H>,
    aggregate: Aggregate<H>,
    pub output: Device,
}

impl<H: Hal> Route<H> {
    pub fn playback(
        hal: Rc<H>,
        output: &Device,
        objects: &[u32],
        permit: Verified,
        gain: f32,
    ) -> Result<Self> {
        Self::open(hal, output, objects, Purpose::App(permit, gain))
    }
    pub fn listen(hal: Rc<H>, output: &Device, diagnostic: bool) -> Result<Self> {
        ready(&*hal)?;
        let own = hal.own_process()?;
        Self::open(hal, output, &[own], Purpose::Check(diagnostic))
    }

    fn open(hal: Rc<H>, output: &Device, objects: &[u32], purpose: Purpose) -> Result<Self> {
        ready(&*hal)?;
        if objects.is_empty() || objects.contains(&0) || hal.output().as_ref() != Some(output) {
            return Err(FAILED);
        }
        ready(&*hal)?;
        let muted = matches!(purpose, Purpose::App(..));
        let tap = hal.create_tap(objects, muted)?;
        let mut aggregate = Aggregate {
            hal: hal.clone(),
            tap,
            id: None,
            objects: objects.to_vec(),
            muted,
        };
        ready(&*hal)?;
        let id = hal.create_aggregate(output, &aggregate.tap)?;
        aggregate.id = Some(id);
        ready(&*hal)?;
        let _ = hal.set_frames(id, 256);
        let mut inputs = None;
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                hal.wait(RETRY);
            }
            ready(&*hal)?;
            inputs = hal.inputs(id, true).filter(|n| *n > 0);
            if inputs.is_some() {
                break;
            }
        }
        let inputs = inputs.ok_or(FAILED)?;
        let index = inputs - 1;
        ready(&*hal)?;
        if !hal.float_output(id) {
            return Err("出力形式を確認してください");
        }
        let client = match purpose {
            Purpose::App(_, gain) => Client::playback(index, gain),
            Purpose::Check(diagnostic) => Client::listener(index, diagnostic),
        };
        let mut io = Io::register(hal, id, client, inputs, Some(index))?;
        io.start(output)?;
        Ok(Self {
            io,
            aggregate,
            output: output.clone(),
        })
    }
    pub fn objects(&self) -> &[u32] {
        &self.aggregate.objects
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
        self.io.start(&self.output)
    }
    pub fn pause(&mut self) -> Result<()> {
        self.io.stop()
    }
    pub fn finish_check(mut self) -> Option<Vec<f32>> {
        self.io.finish()?.captured()
    }
}
