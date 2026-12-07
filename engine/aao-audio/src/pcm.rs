//! Stereo interleaved PCM buffers, windowed-sinc resampler, and zero-copyright built-in tones.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use crate::command::KeySoundId;

/// Immutable interleaved stereo (`[L0, R0, L1, R1, ...]`) `f32` PCM buffer.
#[derive(Debug, Clone)]
pub struct AudioBuffer {
    samples: Box<[f32]>,
    sample_rate: u32,
    frame_count: usize,
}

impl AudioBuffer {
    /// Creates an [`AudioBuffer`] from interleaved stereo `f32` samples.
    ///
    /// If `samples.len()` is odd, the trailing unmatched sample is truncated.
    pub fn from_stereo_interleaved(mut samples: Vec<f32>, sample_rate: u32) -> Self {
        let safe_rate = sample_rate.max(1);
        let frame_count = samples.len() / 2;
        samples.truncate(frame_count * 2);
        Self {
            samples: samples.into_boxed_slice(),
            sample_rate: safe_rate,
            frame_count,
        }
    }

    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.frame_count == 0
    }

    #[inline]
    pub fn duration_sec(&self) -> f64 {
        self.frame_count as f64 / f64::from(self.sample_rate)
    }

    #[inline]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    #[inline]
    pub fn frame(&self, index: usize) -> (f32, f32) {
        if index < self.frame_count {
            let base = index * 2;
            (self.samples[base], self.samples[base + 1])
        } else {
            (0.0, 0.0)
        }
    }

    /// Cubic Catmull-Rom (Hermite) stereo interpolation at fractional frame position `pos`.
    #[inline]
    pub fn sample_hermite(&self, pos: f64) -> (f32, f32) {
        if self.frame_count == 0 || pos < 0.0 || pos >= self.frame_count as f64 {
            return (0.0, 0.0);
        }
        let i1 = pos.floor() as isize;
        let frac = (pos - i1 as f64) as f32;
        if frac == 0.0 {
            return self.frame(i1 as usize);
        }

        let max_idx = (self.frame_count - 1) as isize;
        let idx = |k: isize| k.clamp(0, max_idx) as usize;
        let (l0, r0) = self.frame(idx(i1 - 1));
        let (l1, r1) = self.frame(idx(i1));
        let (l2, r2) = self.frame(idx(i1 + 1));
        let (l3, r3) = self.frame(idx(i1 + 2));

        (
            catmull_rom(l0, l1, l2, l3, frac),
            catmull_rom(r0, r1, r2, r3, frac),
        )
    }
}

#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

/// Resamples interleaved stereo `f32` PCM from `src_rate` to `dst_rate` using a
/// Blackman-windowed sinc kernel (24 taps) with DC gain normalization.
pub fn resample_stereo_interleaved(samples: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    let src_frames = samples.len() / 2;
    if src_frames == 0 || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    if src_rate == dst_rate {
        return samples[..src_frames * 2].to_vec();
    }

    const HALF_TAPS: isize = 12;
    let ratio = f64::from(src_rate) / f64::from(dst_rate);
    let cutoff = (f64::from(dst_rate) / f64::from(src_rate)).min(1.0);
    let dst_frames = ((src_frames as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(dst_frames * 2);

    let max_src = (src_frames - 1) as isize;
    let half_taps_f = HALF_TAPS as f64;
    let window_span = 2.0 * half_taps_f;

    for j in 0..dst_frames {
        let pos = (j as f64) * ratio;
        let center = pos.floor() as isize;
        let start = (center - HALF_TAPS + 1).max(0);
        let end = (center + HALF_TAPS).min(max_src);

        let mut acc_l = 0.0f64;
        let mut acc_r = 0.0f64;
        let mut weight_sum = 0.0f64;

        for k in start..=end {
            let x = pos - (k as f64);
            if x.abs() >= half_taps_f {
                continue;
            }
            let cx = cutoff * x;
            let sinc = if cx.abs() < 1e-12 {
                1.0
            } else {
                let px = PI * cx;
                px.sin() / px
            };
            let u = (x + half_taps_f) / window_span;
            let win = 0.42 - 0.5 * (TAU * u).cos() + 0.08 * (2.0 * TAU * u).cos();
            let w = sinc * win;

            let base = (k as usize) * 2;
            acc_l += f64::from(samples[base]) * w;
            acc_r += f64::from(samples[base + 1]) * w;
            weight_sum += w;
        }

        if weight_sum.abs() > 1e-12 {
            let inv = 1.0 / weight_sum;
            out.push((acc_l * inv) as f32);
            out.push((acc_r * inv) as f32);
        } else {
            out.push(0.0);
            out.push(0.0);
        }
    }

    out
}

/// Synthesizes a crisp, zero-copyright metronome click at `sample_rate` for latency calibration.
pub fn synthesize_metronome_tick(sample_rate: u32, accent: bool) -> Arc<AudioBuffer> {
    let sr = sample_rate.max(8_000);
    let duration_sec = 0.028;
    let frames = ((f64::from(sr) * duration_sec).round() as usize).max(64);
    let freq = if accent { 1560.0 } else { 1040.0 };
    let decay = if accent { 150.0 } else { 175.0 };
    let amp = if accent { 0.72 } else { 0.52 };

    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f64 / f64::from(sr);
        let attack = (t / 0.0008).min(1.0);
        let env = attack * (-decay * t).exp();
        let body = (TAU * freq * t).sin() + 0.35 * (TAU * (freq * 2.0) * t).sin();
        let v = (amp * env * body * 0.75).clamp(-1.0, 1.0) as f32;
        samples.push(v);
        samples.push(v);
    }

    Arc::new(AudioBuffer::from_stereo_interleaved(samples, sr))
}

/// Synthesizes a clean zero-copyright default key sound for smoke testing and fallback use.
pub fn synthesize_default_key_sound(sample_rate: u32, id: KeySoundId) -> Arc<AudioBuffer> {
    let sr = sample_rate.max(8_000);
    let (duration_sec, f_start, f_end, decay, amp, noise_mix) = match id {
        KeySoundId::Tap => (0.045, 920.0, 420.0, 88.0, 0.65, 0.22),
        KeySoundId::Flick => (0.070, 1100.0, 2600.0, 52.0, 0.65, 0.30),
        KeySoundId::Skill => (0.095, 1320.0, 1980.0, 38.0, 0.68, 0.12),
        KeySoundId::Slide => (0.040, 780.0, 520.0, 95.0, 0.56, 0.18),
        KeySoundId::Directional1 => (0.065, 1000.0, 1850.0, 58.0, 0.62, 0.24),
        KeySoundId::Directional2 => (0.075, 1180.0, 2250.0, 50.0, 0.65, 0.26),
        KeySoundId::Directional3 => (0.085, 1360.0, 2650.0, 44.0, 0.68, 0.28),
        KeySoundId::Miss => (0.090, 240.0, 110.0, 42.0, 0.50, 0.15),
        KeySoundId::Great => (0.055, 1020.0, 480.0, 70.0, 0.62, 0.21),
        KeySoundId::Good => (0.060, 760.0, 340.0, 90.0, 0.46, 0.18),
    };

    let frames = ((f64::from(sr) * duration_sec).round() as usize).max(64);
    let mut samples = Vec::with_capacity(frames * 2);
    let mut phase = 0.0f64;
    let mut rng_state: u32 = 0x1234_5678u32.wrapping_add((id.as_index() as u32) * 97_531);

    for i in 0..frames {
        let t = i as f64 / f64::from(sr);
        let progress = (i as f64 / frames as f64).clamp(0.0, 1.0);
        let freq = f_start + (f_end - f_start) * progress;
        phase += TAU * freq / f64::from(sr);

        // Deterministic xorshift32 transient texture (zero heap / zero external rand dep).
        rng_state ^= rng_state << 13;
        rng_state ^= rng_state >> 17;
        rng_state ^= rng_state << 5;
        let noise = ((rng_state as f64 / f64::from(u32::MAX)) * 2.0 - 1.0) * (-180.0 * t).exp();

        let attack = (t / 0.0006).min(1.0);
        let env = attack * (-decay * t).exp();
        let tone = phase.sin() + 0.25 * (phase * 2.0).sin();
        let v =
            (amp * env * ((1.0 - noise_mix) * tone + noise_mix * noise)).clamp(-1.0, 1.0) as f32;
        samples.push(v);
        samples.push(v);
    }

    Arc::new(AudioBuffer::from_stereo_interleaved(samples, sr))
}

/// Synthesizes a seamless loopable slide-hold hum (exact integer number of cycles for click-free wrap).
pub fn synthesize_slide_hold_loop(sample_rate: u32) -> Arc<AudioBuffer> {
    let sr = sample_rate.max(8_000);
    // Choose a ~0.25s loop whose frame length holds exact integer cycles of 320Hz & 640Hz.
    let target_frames = (f64::from(sr) * 0.25).round() as usize;
    let cycles = ((target_frames as f64 * 320.0) / f64::from(sr))
        .round()
        .max(1.0);
    let frames = target_frames.max(256);

    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let u = i as f64 / frames as f64;
        let base = (TAU * cycles * u).sin()
            + 0.30 * (TAU * cycles * 2.0 * u).sin()
            + 0.12 * (TAU * cycles * 3.0 * u).sin();
        let shimmer = 0.85 + 0.15 * (TAU * 2.0 * u).sin();
        let v = (0.18 * shimmer * base).clamp(-1.0, 1.0) as f32;
        samples.push(v);
        samples.push(v);
    }

    Arc::new(AudioBuffer::from_stereo_interleaved(samples, sr))
}
