//! Lock-free real-time audio mixer, fixed voice pool, metronome, and master clock publisher.
//!
//! Strict real-time audio callback guarantees inside [`AudioMixer::render`] and
//! [`AudioMixer::render_stereo_pairs`]:
//! - Zero heap allocations (`Vec` / `Box` / `String` growth)
//! - Zero heap deallocations (replaced `Arc<AudioBuffer>` values are pushed to `reclaim_tx`,
//!   with a fixed RT overflow stash flushed on subsequent callbacks so `Arc::drop` never runs on RT)
//! - Zero mutexes or blocking syscalls

use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::clock::{ClockAnchor, ClockAnchorSlot};
use crate::command::{AudioCommand, KeySoundId, PlaybackRateMode};
use crate::pcm::{AudioBuffer, synthesize_countdown_tick, synthesize_metronome_tick};

/// Maximum simultaneous one-shot voices mixed without heap allocation.
pub const MAX_VOICES: usize = 32;

const SLIDE_HOLD_FADE_SEC: f64 = 0.008;
const BGM_GATE_MICRO_FADE_SEC: f64 = 0.002;
const COINCIDENCE_WINDOW_SEC: f64 = 0.003;
const SOFT_LIMIT_KNEE: f32 = 0.95;
const RECLAIM_STASH_LEN: usize = 16;

const _: () = assert!(KeySoundId::COUNT <= u16::BITS as usize);

/// Paired lock-free SPSC queues for [`AudioMixer`]: `(cmd_tx, cmd_rx, reclaim_tx, reclaim_rx)`.
pub type MixerChannels = (
    Producer<AudioCommand>,
    Consumer<AudioCommand>,
    Producer<Arc<AudioBuffer>>,
    Consumer<Arc<AudioBuffer>>,
);

/// Creates the paired SPSC command queue and retired-buffer reclaim queue for [`AudioMixer`].
pub fn create_mixer_channels(command_capacity: usize, reclaim_capacity: usize) -> MixerChannels {
    let (cmd_tx, cmd_rx) = RingBuffer::new(command_capacity.max(16));
    let (reclaim_tx, reclaim_rx) = RingBuffer::new(reclaim_capacity.max(8));
    (cmd_tx, cmd_rx, reclaim_tx, reclaim_rx)
}

/// Output stereo buffer abstraction supporting both interleaved `&mut [f32]` (CoreAudio/tests)
/// and `&mut [(f32, f32)]` (Android Oboe) without pointer reinterpretation or `unsafe`.
pub trait StereoOutput {
    fn frame_len(&self) -> usize;
    fn zero_all(&mut self);
    fn add_frame(&mut self, index: usize, left: f32, right: f32);
    fn limit_all(&mut self);
}

impl StereoOutput for [f32] {
    #[inline]
    fn frame_len(&self) -> usize {
        self.len() / 2
    }

    #[inline]
    fn zero_all(&mut self) {
        let n = self.frame_len() * 2;
        self[..n].fill(0.0);
    }

    #[inline]
    fn add_frame(&mut self, index: usize, left: f32, right: f32) {
        let base = index * 2;
        self[base] += left;
        self[base + 1] += right;
    }

    #[inline]
    fn limit_all(&mut self) {
        let n = self.frame_len() * 2;
        for s in &mut self[..n] {
            *s = soft_limit(*s);
        }
    }
}

impl StereoOutput for [(f32, f32)] {
    #[inline]
    fn frame_len(&self) -> usize {
        self.len()
    }

    #[inline]
    fn zero_all(&mut self) {
        self.fill((0.0, 0.0));
    }

    #[inline]
    fn add_frame(&mut self, index: usize, left: f32, right: f32) {
        let slot = &mut self[index];
        slot.0 += left;
        slot.1 += right;
    }

    #[inline]
    fn limit_all(&mut self) {
        for slot in self.iter_mut() {
            slot.0 = soft_limit(slot.0);
            slot.1 = soft_limit(slot.1);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceSource {
    KeySound(KeySoundId),
    MetronomeTick,
    MetronomeAccent,
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    active: bool,
    source: VoiceSource,
    cursor_frames: f64,
    gain: f32,
    start_offset_frames: usize,
    spawn_order: u64,
}

impl Voice {
    const EMPTY: Self = Self {
        active: false,
        source: VoiceSource::KeySound(KeySoundId::Tap),
        cursor_frames: 0.0,
        gain: 0.0,
        start_offset_frames: 0,
        spawn_order: 0,
    };
}

struct MetronomeState {
    enabled: bool,
    bpm: f64,
    beats_per_bar: u8,
    elapsed_frames: u64,
    next_beat_index: u64,
}

impl MetronomeState {
    fn new() -> Self {
        Self {
            enabled: false,
            bpm: 120.0,
            beats_per_bar: 4,
            elapsed_frames: 0,
            next_beat_index: 0,
        }
    }

    fn reset(&mut self) {
        self.elapsed_frames = 0;
        self.next_beat_index = 0;
    }
}

/// Lock-free real-time stereo mixer and frame-accurate audio master clock.
pub struct AudioMixer {
    output_sample_rate: u32,
    cmd_rx: Consumer<AudioCommand>,
    reclaim_tx: Producer<Arc<AudioBuffer>>,
    reclaim_stash: [Option<Arc<AudioBuffer>>; RECLAIM_STASH_LEN],
    anchor_slot: Arc<ClockAnchorSlot>,

    bgm: Option<Arc<AudioBuffer>>,
    key_sounds: [Option<Arc<AudioBuffer>>; KeySoundId::COUNT],
    slide_hold_loop: Option<Arc<AudioBuffer>>,
    metronome_tick: Arc<AudioBuffer>,
    metronome_accent: Arc<AudioBuffer>,

    // Transport & clock state
    is_playing: bool,
    cursor_sec: f64,
    bgm_gate_sec: f64,
    playback_rate: f64,
    rate_mode: PlaybackRateMode,
    user_offset_sec: f64,

    // Gains & switches
    bgm_volume: f32,
    se_volume: f32,
    key_sound_enabled: bool,

    // Fixed voice pool + cross-burst coincidence tracker + dedicated slide-hold loop
    voices: [Voice; MAX_VOICES],
    voice_seq: u64,
    coincidence_frames_left: usize,
    coincidence_mask: u16,
    slide_hold_active: bool,
    slide_hold_env: f32,
    slide_hold_cursor_frames: f64,

    metronome: MetronomeState,
}

impl AudioMixer {
    pub fn new(
        output_sample_rate: u32,
        cmd_rx: Consumer<AudioCommand>,
        reclaim_tx: Producer<Arc<AudioBuffer>>,
        anchor_slot: Arc<ClockAnchorSlot>,
    ) -> Self {
        let sr = output_sample_rate.max(8_000);
        let mut key_sounds = [const { None }; KeySoundId::COUNT];
        key_sounds[KeySoundId::Countdown.as_index()] = Some(synthesize_countdown_tick(sr, false));
        key_sounds[KeySoundId::CountdownFinal.as_index()] =
            Some(synthesize_countdown_tick(sr, true));
        Self {
            output_sample_rate: sr,
            cmd_rx,
            reclaim_tx,
            reclaim_stash: [const { None }; RECLAIM_STASH_LEN],
            anchor_slot,
            bgm: None,
            key_sounds,
            slide_hold_loop: None,
            metronome_tick: synthesize_metronome_tick(sr, false),
            metronome_accent: synthesize_metronome_tick(sr, true),
            is_playing: false,
            cursor_sec: 0.0,
            bgm_gate_sec: 0.0,
            playback_rate: 1.0,
            rate_mode: PlaybackRateMode::Varispeed,
            user_offset_sec: 0.0,
            bgm_volume: 1.0,
            se_volume: 1.0,
            key_sound_enabled: true,
            voices: [Voice::EMPTY; MAX_VOICES],
            voice_seq: 0,
            coincidence_frames_left: 0,
            coincidence_mask: 0,
            slide_hold_active: false,
            slide_hold_env: 0.0,
            slide_hold_cursor_frames: 0.0,
            metronome: MetronomeState::new(),
        }
    }

    #[inline]
    pub fn output_sample_rate(&self) -> u32 {
        self.output_sample_rate
    }

    #[inline]
    pub fn set_output_sample_rate(&mut self, sample_rate: u32) {
        self.output_sample_rate = sample_rate.max(8_000);
    }

    #[inline]
    pub fn playback_rate_mode(&self) -> PlaybackRateMode {
        self.rate_mode
    }

    /// Renders one interleaved stereo `f32` quantum (`[L0, R0, L1, R1, ...]`) and publishes
    /// a lock-free [`ClockAnchor`] aligned to `host_time_ns`.
    pub fn render(&mut self, out: &mut [f32], host_time_ns: u64, output_latency_sec: f64) {
        self.render_into(out, host_time_ns, output_latency_sec);
    }

    /// Renders one stereo-pair quantum (`&mut [(f32, f32)]`, used safely by Android Oboe without
    /// any tuple-to-slice pointer cast) and publishes [`ClockAnchor`].
    pub fn render_stereo_pairs(
        &mut self,
        out: &mut [(f32, f32)],
        host_time_ns: u64,
        output_latency_sec: f64,
    ) {
        self.render_into(out, host_time_ns, output_latency_sec);
    }

    fn render_into<O: StereoOutput + ?Sized>(
        &mut self,
        out: &mut O,
        host_time_ns: u64,
        output_latency_sec: f64,
    ) {
        let num_frames = out.frame_len();
        if num_frames == 0 {
            return;
        }
        let safe_latency = if output_latency_sec.is_finite() && output_latency_sec >= 0.0 {
            output_latency_sec
        } else {
            0.0
        };

        self.flush_reclaim_stash();
        self.drain_commands();

        // Publish ClockAnchor for the start of this callback quantum:
        // - When playing at `playback_rate`, `safe_latency` wall seconds corresponds to
        //   `safe_latency * playback_rate` song seconds.
        // - When paused, the cursor is stationary so no latency shift is subtracted.
        let sr_f64 = f64::from(self.output_sample_rate);
        let anchor = if !self.is_playing && self.metronome.enabled {
            let raw_metro_sec = (self.metronome.elapsed_frames as f64 / sr_f64) - safe_latency;
            ClockAnchor::new(
                host_time_ns,
                raw_metro_sec,
                1.0,
                safe_latency,
                self.user_offset_sec,
                true,
                true,
            )
        } else {
            let raw_audio_sec = if self.is_playing {
                self.cursor_sec - safe_latency * self.playback_rate
            } else {
                self.cursor_sec
            };
            ClockAnchor::new(
                host_time_ns,
                raw_audio_sec,
                self.playback_rate,
                safe_latency,
                self.user_offset_sec,
                self.is_playing,
                true,
            )
        };
        self.anchor_slot.publish(anchor);

        if self.metronome.enabled {
            self.schedule_metronome_clicks(num_frames, sr_f64);
        }

        out.zero_all();

        // 1. Mix BGM (with leading silence window `bgm_gate_sec` and cubic Hermite Varispeed).
        if self.is_playing {
            let dt_per_frame = self.playback_rate / sr_f64;
            if let Some(bgm) = self.bgm.as_ref() {
                let bgm_sr = f64::from(bgm.sample_rate());
                let bgm_vol = self.bgm_volume;
                let gate = self.bgm_gate_sec;
                let use_micro_fade = gate > 0.0;

                for i in 0..num_frames {
                    let t = self.cursor_sec + (i as f64) * dt_per_frame;
                    if t >= gate && t >= 0.0 && bgm_vol > 0.0 {
                        let pos_frames = t * bgm_sr;
                        let (l, r) = bgm.sample_hermite(pos_frames);
                        let gate_fade = if use_micro_fade {
                            let elapsed = t - gate;
                            if elapsed < BGM_GATE_MICRO_FADE_SEC {
                                (elapsed / BGM_GATE_MICRO_FADE_SEC) as f32
                            } else {
                                1.0
                            }
                        } else {
                            1.0
                        };
                        let gain = bgm_vol * gate_fade;
                        out.add_frame(i, l * gain, r * gain);
                    }
                }
            }
            self.cursor_sec += (num_frames as f64) * dt_per_frame;

            // BGM 播完即停在结尾：主时钟不再越过音频末尾继续走（UI 时间同步冻结）。
            if let Some(bgm) = self.bgm.as_ref() {
                let end_sec = bgm.duration_sec();
                if self.cursor_sec >= end_sec {
                    self.cursor_sec = end_sec;
                    self.is_playing = false;
                }
            }
        }

        // 2. Mix active one-shot voices (key sounds + metronome ticks).
        let se_vol = self.se_volume;
        let ks_enabled = self.key_sound_enabled;
        for idx in 0..MAX_VOICES {
            if !self.voices[idx].active {
                continue;
            }
            let voice = self.voices[idx];
            let is_metronome = matches!(
                voice.source,
                VoiceSource::MetronomeTick | VoiceSource::MetronomeAccent
            );
            let buf_opt = match voice.source {
                VoiceSource::KeySound(id) => self.key_sounds[id.as_index()].as_deref(),
                VoiceSource::MetronomeTick => Some(self.metronome_tick.as_ref()),
                VoiceSource::MetronomeAccent => Some(self.metronome_accent.as_ref()),
            };
            let Some(buf) = buf_opt else {
                self.voices[idx].active = false;
                continue;
            };

            let step = f64::from(buf.sample_rate()) / sr_f64;
            let max_frames = buf.frame_count() as f64;
            let is_countdown = matches!(
                voice.source,
                VoiceSource::KeySound(id) if is_countdown_key_sound(id)
            );
            let gain = if is_metronome {
                voice.gain
            } else if is_countdown || ks_enabled {
                voice.gain * se_vol
            } else {
                0.0
            };

            let start_i = voice.start_offset_frames.min(num_frames);
            let mut pos = voice.cursor_frames;
            let mut still_active = true;
            for i in start_i..num_frames {
                if pos >= max_frames {
                    still_active = false;
                    break;
                }
                if gain > 0.0 {
                    let (l, r) = if (step - 1.0).abs() < 1e-9 && pos.fract() == 0.0 {
                        buf.frame(pos as usize)
                    } else {
                        buf.sample_hermite(pos)
                    };
                    out.add_frame(i, l * gain, r * gain);
                }
                pos += step;
            }

            if pos >= max_frames {
                still_active = false;
            }
            self.voices[idx].cursor_frames = pos;
            self.voices[idx].start_offset_frames = 0;
            self.voices[idx].active = still_active;
        }

        // 3. Mix dedicated slide-hold looping channel with click-free fade-in/out.
        if let Some(loop_buf) = self.slide_hold_loop.as_deref()
            && !loop_buf.is_empty()
        {
            let fade_step = (1.0 / (SLIDE_HOLD_FADE_SEC * sr_f64)) as f32;
            let loop_len = loop_buf.frame_count() as f64;
            let step = f64::from(loop_buf.sample_rate()) / sr_f64;
            let target_active = self.slide_hold_active;

            if target_active || self.slide_hold_env > 0.0 {
                for i in 0..num_frames {
                    if target_active {
                        self.slide_hold_env = (self.slide_hold_env + fade_step).min(1.0);
                    } else {
                        self.slide_hold_env = (self.slide_hold_env - fade_step).max(0.0);
                    }

                    if self.slide_hold_env > 0.0 {
                        if ks_enabled && se_vol > 0.0 {
                            let (l, r) = loop_buf.sample_hermite_loop(self.slide_hold_cursor_frames);
                            let g = self.slide_hold_env * se_vol;
                            out.add_frame(i, l * g, r * g);
                        }
                        self.slide_hold_cursor_frames += step;
                        if self.slide_hold_cursor_frames >= loop_len {
                            self.slide_hold_cursor_frames -= loop_len;
                        }
                    } else {
                        self.slide_hold_cursor_frames = 0.0;
                    }
                }
            }
        } else {
            self.slide_hold_env = 0.0;
            self.slide_hold_cursor_frames = 0.0;
        }

        // 4. Final stereo soft limiter: transparent below 0.95, strictly bounded within [-1.0, 1.0].
        out.limit_all();

        // Advance cross-burst coincidence window & metronome counter.
        if self.coincidence_frames_left > num_frames {
            self.coincidence_frames_left -= num_frames;
        } else {
            self.coincidence_frames_left = 0;
            self.coincidence_mask = 0;
        }

        if self.metronome.enabled {
            self.metronome.elapsed_frames = self
                .metronome
                .elapsed_frames
                .saturating_add(num_frames as u64);
        }
    }

    fn drain_commands(&mut self) {
        let mut pending_gains = [0.0f32; KeySoundId::COUNT];

        while let Ok(cmd) = self.cmd_rx.pop() {
            match cmd {
                AudioCommand::Play => {
                    // 播放到 BGM 末尾后再次 Play：从头重播，避免停在结尾无声。
                    if let Some(bgm) = self.bgm.as_ref()
                        && self.cursor_sec >= bgm.duration_sec()
                    {
                        self.cursor_sec = 0.0;
                    }
                    self.is_playing = true;
                }
                AudioCommand::Pause => {
                    self.is_playing = false;
                }
                AudioCommand::Seek {
                    song_time_sec,
                    bgm_gate_sec,
                } => {
                    if song_time_sec.is_finite() {
                        self.cursor_sec = song_time_sec;
                    }
                    self.bgm_gate_sec = bgm_gate_sec
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0)
                        .max(0.0);
                }
                AudioCommand::SetRate { rate, mode } => {
                    if rate.is_finite() {
                        self.playback_rate = rate.clamp(0.25, 4.0);
                    }
                    self.rate_mode = mode;
                }
                AudioCommand::SetBgmVolume(v) => {
                    if v.is_finite() {
                        self.bgm_volume = v.clamp(0.0, 2.0);
                    }
                }
                AudioCommand::SetSeVolume(v) => {
                    if v.is_finite() {
                        self.se_volume = v.clamp(0.0, 2.0);
                    }
                }
                AudioCommand::SetKeySoundEnabled(enabled) => {
                    self.key_sound_enabled = enabled;
                }
                AudioCommand::SetUserOffsetSec(offset_sec) => {
                    if offset_sec.is_finite() {
                        self.user_offset_sec = offset_sec.clamp(-2.0, 2.0);
                    }
                }
                AudioCommand::TriggerKeySound { id, gain } => {
                    let safe_gain = if gain.is_finite() {
                        gain.clamp(0.0, 4.0)
                    } else {
                        1.0
                    };
                    let slot = &mut pending_gains[id.as_index()];
                    if safe_gain > *slot {
                        *slot = safe_gain;
                    }
                }
                AudioCommand::SetSlideHoldLoop { active } => {
                    self.slide_hold_active = active;
                }
                AudioCommand::SetMetronome {
                    enabled,
                    bpm,
                    beats_per_bar,
                } => {
                    let was_enabled = self.metronome.enabled;
                    self.metronome.enabled = enabled;
                    if bpm.is_finite() {
                        self.metronome.bpm = bpm.clamp(30.0, 300.0);
                    }
                    self.metronome.beats_per_bar = beats_per_bar.max(1);
                    if enabled && !was_enabled {
                        self.metronome.reset();
                    }
                }
                AudioCommand::SwapBgm(new_buf) => {
                    let old = core::mem::replace(&mut self.bgm, new_buf);
                    self.retire_buffer(old);
                }
                AudioCommand::StopAndClearBgm => {
                    self.is_playing = false;
                    self.cursor_sec = 0.0;
                    self.bgm_gate_sec = 0.0;
                    self.slide_hold_active = false;
                    let old = self.bgm.take();
                    self.retire_buffer(old);
                }
                AudioCommand::SwapKeySound { id, buffer } => {
                    for v in &mut self.voices {
                        if v.active && v.source == VoiceSource::KeySound(id) {
                            v.active = false;
                        }
                    }
                    let old = core::mem::replace(&mut self.key_sounds[id.as_index()], buffer);
                    self.retire_buffer(old);
                }
                AudioCommand::SwapSlideHoldLoop(buffer) => {
                    self.slide_hold_cursor_frames = 0.0;
                    let old = core::mem::replace(&mut self.slide_hold_loop, buffer);
                    self.retire_buffer(old);
                }
            }
        }

        // Partition audible triggers: UI countdown ticks stay outside gameplay coincidence math.
        let mut gameplay_new_mask: u16 = 0;
        for id in KeySoundId::ALL {
            let idx = id.as_index();
            let gain = pending_gains[idx];
            if gain <= 0.0 || self.key_sounds[idx].is_none() || self.se_volume <= 0.0 {
                continue;
            }
            if is_countdown_key_sound(id) {
                self.spawn_voice(VoiceSource::KeySound(id), gain, 0);
            } else if self.key_sound_enabled {
                gameplay_new_mask |= 1u16 << idx;
            }
        }

        // Deduplicate gameplay triggers by `KeySoundId` and apply a single 1/sqrt(M) normalization
        // over audible distinct slots within a fixed-anchor `COINCIDENCE_WINDOW_SEC` window.
        if gameplay_new_mask != 0 {
            let fresh_window = self.coincidence_frames_left == 0;
            let prior_mask = if fresh_window {
                0
            } else {
                self.coincidence_mask
            };
            let spawn_mask = gameplay_new_mask & !prior_mask;
            if spawn_mask != 0 {
                let total_mask = prior_mask | spawn_mask;
                let distinct_count = total_mask.count_ones();
                if fresh_window {
                    self.coincidence_frames_left = ((f64::from(self.output_sample_rate)
                        * COINCIDENCE_WINDOW_SEC)
                        .round() as usize)
                        .max(1);
                }
                self.coincidence_mask = total_mask;

                let norm = if distinct_count > 1 {
                    1.0 / (distinct_count as f32).sqrt()
                } else {
                    1.0
                };
                for id in KeySoundId::ALL {
                    let idx = id.as_index();
                    if (spawn_mask & (1u16 << idx)) != 0 {
                        self.spawn_voice(
                            VoiceSource::KeySound(id),
                            pending_gains[idx] * norm,
                            0,
                        );
                    }
                }
            }
        }
    }

    fn schedule_metronome_clicks(&mut self, num_frames: usize, sr_f64: f64) {
        let frames_per_beat = (60.0 / self.metronome.bpm) * sr_f64;
        if !frames_per_beat.is_finite() || frames_per_beat < 1.0 {
            return;
        }
        let window_start = self.metronome.elapsed_frames;
        let window_end = window_start.saturating_add(num_frames as u64);

        loop {
            let beat_frame =
                ((self.metronome.next_beat_index as f64) * frames_per_beat).round() as u64;
            if beat_frame >= window_end {
                break;
            }
            let offset = beat_frame.saturating_sub(window_start) as usize;
            let is_accent = self
                .metronome
                .next_beat_index
                .is_multiple_of(u64::from(self.metronome.beats_per_bar));
            let source = if is_accent {
                VoiceSource::MetronomeAccent
            } else {
                VoiceSource::MetronomeTick
            };
            self.spawn_voice(source, 1.0, offset.min(num_frames - 1));
            self.metronome.next_beat_index = self.metronome.next_beat_index.saturating_add(1);
        }
    }

    fn spawn_voice(&mut self, source: VoiceSource, gain: f32, start_offset_frames: usize) {
        self.voice_seq = self.voice_seq.wrapping_add(1);
        let new_voice = Voice {
            active: true,
            source,
            cursor_frames: 0.0,
            gain,
            start_offset_frames,
            spawn_order: self.voice_seq,
        };

        let mut target_idx = 0usize;
        let mut oldest_order = u64::MAX;
        for (i, v) in self.voices.iter().enumerate() {
            if !v.active {
                target_idx = i;
                break;
            }
            if v.spawn_order < oldest_order {
                oldest_order = v.spawn_order;
                target_idx = i;
            }
        }
        self.voices[target_idx] = new_voice;
    }

    #[inline]
    fn flush_reclaim_stash(&mut self) {
        for slot in &mut self.reclaim_stash {
            if let Some(arc) = slot.take()
                && let Err(rtrb::PushError::Full(back)) = self.reclaim_tx.push(arc)
            {
                *slot = Some(back);
                break;
            }
        }
    }

    #[inline]
    fn retire_buffer(&mut self, buf: Option<Arc<AudioBuffer>>) {
        let Some(arc) = buf else {
            return;
        };
        if let Err(rtrb::PushError::Full(back)) = self.reclaim_tx.push(arc) {
            // Stash without dropping on the RT thread so a subsequent callback flushes it
            // once the control thread drains `reclaim_rx`.
            for slot in &mut self.reclaim_stash {
                if slot.is_none() {
                    *slot = Some(back);
                    return;
                }
            }
            // Only reachable if >80 buffers are retired without a single control-thread drain.
            let _ = back;
        }
    }
}

#[inline]
const fn is_countdown_key_sound(id: KeySoundId) -> bool {
    matches!(id, KeySoundId::Countdown | KeySoundId::CountdownFinal)
}

#[inline]
fn soft_limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let abs = x.abs();
    if abs <= SOFT_LIMIT_KNEE {
        x
    } else {
        let headroom = 1.0 - SOFT_LIMIT_KNEE;
        let excess = (abs - SOFT_LIMIT_KNEE) / headroom;
        let limited = SOFT_LIMIT_KNEE + headroom * excess.tanh();
        x.signum() * limited.min(1.0)
    }
}
