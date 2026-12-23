//! Smorza / MixerCore/TapRenderer.swift, single destination, attenuation only.
//! The IOProc owns Client exclusively. Only Meters crosses the thread boundary.
use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
use std::{
    ptr::{self, NonNull},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

#[derive(Default)]
pub(super) struct Meters {
    target: AtomicU32,
    peak: AtomicU32,
    pub calls: AtomicU32,
}
impl Meters {
    pub fn set(&self, gain: f32) {
        self.target.store(gain.to_bits(), Relaxed);
    }
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Relaxed))
    }
    fn record(&self, peak: f32) {
        // Nonnegative finite floats have the same ordering as their bit patterns.
        if peak > 0. {
            self.peak.fetch_max(peak.to_bits(), Relaxed);
        }
    }
}

pub(super) struct Client {
    meters: Arc<Meters>,
    job: Job,
}
enum Job {
    Playback {
        index: usize,
        current: f32,
    },
    Listen {
        index: usize,
        capture: Option<Box<[f32]>>,
        filled: usize,
    },
    Signal {
        wave: Option<Box<[f32; 256]>>,
        phase: usize,
    },
}

// The diagnostic uses the very same converter as playback on a short, in-memory
// sample of its own sine. No captured input is ever played by the listen IOProc.
const TEST_SAMPLES: usize = 8192;
impl Client {
    pub fn playback(index: usize, gain: f32) -> Self {
        let meters = Arc::new(Meters::default());
        meters.set(gain);
        Self {
            meters,
            job: Job::Playback {
                index,
                current: gain,
            },
        }
    }
    pub fn listener(index: usize, diagnostic: bool) -> Self {
        Self {
            meters: Arc::default(),
            job: Job::Listen {
                index,
                capture: diagnostic.then(|| vec![0.; TEST_SAMPLES].into_boxed_slice()),
                filled: 0,
            },
        }
    }
    pub fn signal(diagnostic: bool) -> Self {
        let wave = diagnostic.then(|| {
            Box::new(std::array::from_fn(|i| {
                (std::f32::consts::TAU * i as f32 / 256.).sin() * 0.001
            }))
        });
        let meters = Arc::new(Meters::default());
        meters.set(1.);
        Self {
            meters,
            job: Job::Signal { wave, phase: 0 },
        }
    }
    pub fn meters(&self) -> Arc<Meters> {
        self.meters.clone()
    }
    pub fn captured(self) -> Option<Vec<f32>> {
        match self.job {
            Job::Listen {
                capture: Some(buf),
                filled,
                ..
            } => {
                let mut data = buf.into_vec();
                data.truncate(filled);
                Some(data)
            }
            _ => None,
        }
    }

    /// # Safety
    /// HAL supplies complete flexible lists and disjoint, writable output storage
    /// for this call. The caller serializes calls to this particular client.
    pub unsafe fn process(
        &mut self,
        input: NonNull<AudioBufferList>,
        output: NonNull<AudioBufferList>,
    ) {
        unsafe fn buffers<'a>(list: NonNull<AudioBufferList>) -> &'a [AudioBuffer] {
            let list = list.as_ptr();
            unsafe {
                std::slice::from_raw_parts(
                    (&raw const (*list).mBuffers).cast::<AudioBuffer>(),
                    (*list).mNumberBuffers as usize,
                )
            }
        }
        unsafe {
            self.run(buffers(input), buffers(output));
        }
    }

    // Same memory contract as process(). AudioBuffer describes memory owned by
    // the caller. Disabled input streams still have entries with null mData.
    unsafe fn run(&mut self, inputs: &[AudioBuffer], outputs: &[AudioBuffer]) {
        for b in outputs {
            if !b.mData.is_null() {
                unsafe {
                    ptr::write_bytes(b.mData.cast::<u8>(), 0, b.mDataByteSize as usize);
                }
            }
        }
        let first = self.meters.calls.fetch_add(1, Relaxed) == 0;
        let to = f32::from_bits(self.meters.target.load(Relaxed));
        let index = match &mut self.job {
            Job::Signal { wave, phase } => {
                if to == 0. {
                    return;
                }
                let mut advance = 0;
                for b in outputs {
                    let n = b.mNumberChannels as usize;
                    let frames = frame_count(b);
                    advance = advance.max(frames);
                    for i in 0..frames {
                        let v = wave
                            .as_ref()
                            .and_then(|w| w.get((*phase + i) % 256))
                            .copied()
                            .unwrap_or(0.00001); // -100 dBFS DC
                        for c in 0..n {
                            unsafe {
                                *b.mData.cast::<f32>().add(i * n + c) = v;
                            }
                        }
                    }
                }
                *phase = (*phase + advance) % 256;
                return;
            }
            Job::Listen { index, .. } => *index,
            Job::Playback { index, current } => {
                // Edits during a pause must apply to the very first frame.
                // Ramp only from a level actually heard during this run.
                if first {
                    *current = to;
                }
                *index
            }
        };
        let Some(left) = inputs.get(index) else {
            return;
        };
        let split = left.mNumberChannels == 1;
        let right = if split {
            inputs.get(index.saturating_add(1)).unwrap_or(left)
        } else {
            left
        };
        let source_frames = frame_count(left).max(frame_count(right));
        if source_frames == 0 {
            return;
        }

        let mut peak = 0_f32;
        if let Job::Listen {
            capture, filled, ..
        } = &mut self.job
        {
            for i in 0..source_frames {
                let (l, r) = unsafe { samples(left, right, i) };
                peak = peak.max(l.abs()).max(r.abs());
                if let Some(buf) = capture
                    && (*filled > 0 || peak > 0.)
                    && let Some([a, b]) = buf.get_mut(*filled..*filled + 2)
                {
                    *a = l;
                    *b = r;
                    *filled += 2;
                }
            }
            self.meters.record(peak);
            return;
        }

        let Job::Playback { current, .. } = &mut self.job else {
            return;
        };
        let mut total = 0usize;
        let mut frames = 0;
        for b in outputs {
            total = total.saturating_add(b.mNumberChannels as usize);
            frames = frames.max(frame_count(b));
        }
        if frames == 0 {
            return;
        }
        let from = *current;
        *current = to;
        let step = (to - from) / frames as f32;
        for i in 0..source_frames {
            let (l, r) = unsafe { samples(left, right, i) };
            peak = peak.max(l.abs()).max(r.abs());
            if i >= frames {
                continue;
            }
            let gain = if i + 1 == frames {
                to
            } else {
                from + step * (i + 1) as f32
            };
            let (l, r) = (l * gain, r * gain);
            let mut first = 0;
            for b in outputs {
                if first >= 2 {
                    break;
                }
                let n = b.mNumberChannels as usize;
                if i < frame_count(b) {
                    for c in 0..n.min(2 - first) {
                        let v = match (total, first + c) {
                            (1, _) => l * 0.5 + r * 0.5,
                            (_, 0) => l,
                            _ => r,
                        };
                        unsafe {
                            *b.mData.cast::<f32>().add(i * n + c) = v.clamp(-1., 1.);
                        }
                    }
                }
                first += n;
            }
        }
        self.meters.record(peak);
    }
}

fn frame_count(b: &AudioBuffer) -> usize {
    let channels = b.mNumberChannels as usize;
    if channels == 0 || b.mData.is_null() || !b.mData.cast::<f32>().is_aligned() {
        return 0;
    }
    b.mDataByteSize as usize / size_of::<f32>() / channels
}

unsafe fn samples(l: &AudioBuffer, r: &AudioBuffer, frame: usize) -> (f32, f32) {
    let read = |b: &AudioBuffer, channel: usize| {
        let n = b.mNumberChannels as usize;
        if frame >= frame_count(b) || channel >= n {
            return 0.;
        }
        let value = unsafe { *b.mData.cast::<f32>().add(frame * n + channel) };
        if value.is_finite() { value } else { 0. }
    };
    (read(l, 0), read(r, usize::from(l.mNumberChannels > 1)))
}

fn buffer(channels: u32, samples: &mut [f32]) -> AudioBuffer {
    AudioBuffer {
        mNumberChannels: channels,
        mDataByteSize: size_of_val(samples) as u32,
        mData: samples.as_mut_ptr().cast(),
    }
}

pub(super) fn check_rms(mut input: Vec<f32>) -> Result<String, &'static str> {
    fn rms(data: &[f32]) -> f64 {
        (data.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / data.len() as f64).sqrt()
    }
    if input.len() < 512 || !input.len().is_multiple_of(2) {
        return Err("確認音が不足しています");
    }
    let reference = rms(&input);
    if !reference.is_finite() || reference <= 0. {
        return Err("確認音を取得できません");
    }
    let mut result = format!("input RMS={reference:.9}\n");
    let mut out = vec![0.; input.len()];
    for value in [100, 50, 0] {
        let mut client = Client::playback(0, super::Level::new(value).gain());
        unsafe {
            client.run(&[buffer(2, &mut input)], &[buffer(2, &mut out)]);
        }
        let actual = rms(&out);
        let expected = reference * (f64::from(value) / 100.).powi(2);
        result.push_str(&format!(
            "{value:3}% RMS={actual:.9} expected={expected:.9}\n"
        ));
        if !actual.is_finite() || (actual - expected).abs() > reference * 0.001 {
            return Err("音量の計算結果が一致しません");
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_stereo_surround_and_split_channels_never_leave_stale_output() {
        let mut client = Client::playback(0, 1.);
        let mut input = [1., -1., 0.5, 0.25];
        let src = [buffer(2, &mut input)];
        let mut mono = [9.; 3];
        let mut stereo = [9.; 4];
        let mut six = [9.; 12];
        let (mut l, mut r, mut extra) = ([9.; 2], [9.; 2], [9.; 6]);
        unsafe {
            client.run(&src, &[buffer(1, &mut mono)]);
            client.run(&src, &[buffer(2, &mut stereo)]);
            client.run(&src, &[buffer(6, &mut six)]);
            client.run(
                &src,
                &[buffer(1, &mut l), buffer(1, &mut r), buffer(3, &mut extra)],
            );
        }
        assert_eq!(mono, [0., 0.375, 0.]);
        assert_eq!(stereo, input);
        assert_eq!(six, [1., -1., 0., 0., 0., 0., 0.5, 0.25, 0., 0., 0., 0.]);
        assert_eq!((l, r, extra), ([1., 0.5], [-1., 0.25], [0.; 6]));
        assert_eq!(client.meters.take_peak(), 1.);
        assert_eq!(client.meters.take_peak(), 0.);
        assert_eq!(client.meters.calls.load(Relaxed), 4);
    }

    #[test]
    fn split_input_and_different_lengths_respect_each_buffer() {
        let mut client = Client::playback(1, 1.);
        let mut l = [0.25, 0.5, 0.75];
        let mut r = [-0.5, -0.25];
        let inputs = [
            buffer(1, &mut [1.; 3]),
            buffer(1, &mut l),
            buffer(1, &mut r),
        ];
        let mut out_l = [5.; 1];
        let mut out_r = [5.; 4];
        unsafe {
            client.run(&inputs, &[buffer(1, &mut out_l), buffer(1, &mut out_r)]);
        }
        assert_eq!(out_l, [0.25]);
        assert_eq!(out_r, [-0.5, -0.25, 0., 0.]);
        assert_eq!(client.meters.take_peak(), 0.75);
    }

    #[test]
    fn silence_bad_samples_and_missing_buffers_are_safe() {
        let mut client = Client::playback(0, 1.);
        let mut out = [8.; 5];
        let null = AudioBuffer {
            mNumberChannels: 2,
            mDataByteSize: 32,
            mData: ptr::null_mut(),
        };
        unsafe {
            client.run(&[], &[]);
            client.run(&[null], &[null, buffer(2, &mut out)]);
            assert_eq!(out, [0.; 5]);
            out.fill(8.);
            client.run(&[buffer(0, &mut [1.])], &[buffer(2, &mut out)]);
            assert_eq!(out, [0.; 5]);
            client.run(
                &[buffer(2, &mut [f32::NAN, 0.5, f32::INFINITY, -0.1, 1.])],
                &[buffer(2, &mut out)],
            );
        }
        assert_eq!(out, [0., 0.5, 0., -0.1, 0.]);
        assert_eq!(client.meters.take_peak(), 0.5);
    }

    #[test]
    fn ramp_reaches_target_then_muting_keeps_measuring_the_input() {
        let mut client = Client::playback(0, 0.);
        let mut out = [9.; 8];
        let mut input = [1.; 4];
        let src = [buffer(1, &mut input)];
        let dst = [buffer(2, &mut out)];
        unsafe {
            client.run(&src, &dst);
            assert_eq!(out, [0.; 8]);
            assert_eq!(client.meters.take_peak(), 1.);
            client.meters.set(1.);
            client.run(&src, &dst);
            assert_eq!(out, [0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1., 1.]);
            client.run(&src, &dst);
            assert_eq!(out, [1.; 8]);
            client.meters.set(0.);
            client.run(&src, &dst);
            assert_eq!(out, [0.75, 0.75, 0.5, 0.5, 0.25, 0.25, 0., 0.]);
        }
    }

    #[test]
    fn check_only_hears_the_tap_and_never_echoes() {
        let mut monitor = Client::listener(1, false);
        let mut out = [1.; 8];
        let mut unrelated = [1.; 8];
        let mut tapped = [0.; 8];
        let inputs = [buffer(2, &mut unrelated), buffer(2, &mut tapped)];
        let dst = [buffer(2, &mut out)];
        unsafe {
            monitor.run(&inputs[..1], &dst);
            monitor.run(&inputs, &dst);
            assert_eq!(monitor.meters.take_peak(), 0.);
            Client::signal(false).run(&[], &inputs[1..]);
            monitor.run(&inputs, &dst);
        }
        assert_eq!(tapped, [0.00001; 8]);
        assert_eq!(monitor.meters.take_peak(), 0.00001);
        assert_eq!(out, [0.; 8]);
        assert!(monitor.captured().is_none());
    }

    #[test]
    fn diagnostic_rms_uses_only_synthetic_memory() {
        let mut input = [0.; 1024];
        let mut out = [1.; 1024];
        let src = [buffer(2, &mut input)];
        let mut client = Client::listener(0, true);
        unsafe {
            Client::signal(true).run(&[], &src);
            client.run(&src, &[buffer(2, &mut out)]);
        }
        assert_eq!(out, [0.; 1024]);
        let report = check_rms(client.captured().unwrap()).unwrap();
        assert!(report.contains("100% RMS=0.000707"));
        assert!(report.contains(" 50% RMS=0.000176"));
        assert!(report.contains("  0% RMS=0.000000000"));
        assert!(check_rms(vec![0.; 1024]).is_err());
    }
}
