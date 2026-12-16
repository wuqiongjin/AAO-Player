//! High-level cross-platform `AudioEngine` facade owning the SPSC control side,
//! retired-buffer reclaim queue, synthetic clock fallback, and native platform stream.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use rtrb::{Consumer, Producer};

use crate::backend::{
    AudioStreamInfo, IosSessionMetrics, PlatformAudioEvent, PlatformBackend, open_platform_backend,
};
use crate::clock::{ClockAnchor, ClockAnchorSlot, SyntheticClock, host_time_ns};
use crate::command::{AudioCommand, KeySoundId, PlaybackRateMode};
use crate::decode::{AudioError, decode_audio_bytes, decode_audio_file, decode_slide_hold_loop_file};
use crate::mixer::{AudioMixer, create_mixer_channels};
use crate::pcm::{AudioBuffer, synthesize_default_key_sound, synthesize_slide_hold_loop};

const DEFAULT_SAMPLE_RATE: u32 = 48_000;
const COMMAND_QUEUE_CAPACITY: usize = 512;
const RECLAIM_QUEUE_CAPACITY: usize = 64;

pub struct AudioEngine {
    cmd_tx: Producer<AudioCommand>,
    reclaim_rx: Consumer<Arc<AudioBuffer>>,
    anchor_slot: Arc<ClockAnchorSlot>,
    synthetic: SyntheticClock,
    parked_mixer: Option<AudioMixer>,
    backend: Option<Box<dyn PlatformBackend>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let anchor_slot = Arc::new(ClockAnchorSlot::new());
        let (cmd_tx, cmd_rx, reclaim_tx, reclaim_rx) =
            create_mixer_channels(COMMAND_QUEUE_CAPACITY, RECLAIM_QUEUE_CAPACITY);
        let mixer = AudioMixer::new(
            DEFAULT_SAMPLE_RATE,
            cmd_rx,
            reclaim_tx,
            Arc::clone(&anchor_slot),
        );
        Self {
            cmd_tx,
            reclaim_rx,
            anchor_slot,
            synthetic: SyntheticClock::new(),
            parked_mixer: Some(mixer),
            backend: None,
        }
    }

    pub fn start(&mut self) -> Result<AudioStreamInfo, AudioError> {
        if let Some(backend) = self.backend.as_ref() {
            let info = backend.info();
            if info.running {
                return Ok(info);
            }
            self.stop();
        }

        let mixer = self.parked_mixer.take().ok_or_else(|| {
            AudioError::Backend("audio mixer unavailable while restarting".into())
        })?;

        match open_platform_backend(mixer) {
            Ok(backend) => {
                let info = backend.info();
                self.backend = Some(backend);
                self.drain_reclaimed_buffers();
                // Synthetic key sounds are a host/stub-only fallback. Mobile builds must load the
                // real keysound pack via `aao_audio_load_key_sound` instead (ticket 03 scope 5).
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                self.load_default_synth_key_sounds();
                Ok(info)
            }
            Err((err, returned_mixer)) => {
                self.parked_mixer = Some(*returned_mixer);
                Err(err)
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(backend) = self.backend.take() {
            self.parked_mixer = backend.stop_and_take_mixer();
        }
        self.synthetic.pause(host_time_ns());
        self.drain_reclaimed_buffers();
    }

    pub fn stream_info(&self) -> AudioStreamInfo {
        if let Some(backend) = self.backend.as_ref() {
            backend.info()
        } else {
            AudioStreamInfo::default()
        }
    }

    pub fn anchor_slot(&self) -> Arc<ClockAnchorSlot> {
        Arc::clone(&self.anchor_slot)
    }

    /// Reads the latest [`ClockAnchor`], falling back to the monotonic synthetic clock
    /// when no hardware audio backend is running. Never publishes to `anchor_slot`, preserving
    /// strict single-writer seqlock invariants.
    pub fn clock_anchor(&self) -> ClockAnchor {
        let info = self.stream_info();
        if info.running && info.hardware_backed {
            self.anchor_slot.read()
        } else {
            self.synthetic.snapshot_at(host_time_ns())
        }
    }

    pub fn song_time_now(&self) -> f64 {
        let now = host_time_ns();
        self.clock_anchor().song_time_at_host_ns(now)
    }

    pub fn output_sample_rate(&self) -> u32 {
        self.stream_info().sample_rate.max(8_000)
    }

    /// Decodes a BGM audio file directly from a local filesystem path (intended to be called
    /// from a background loader thread; never passes audio via JS Bridge Base64) and resamples
    /// to the active hardware output sample rate.
    pub fn load_bgm_file(&mut self, path: &Path) -> Result<f64, AudioError> {
        let target_sr = self.output_sample_rate();
        let buffer = decode_audio_file(path, target_sr)?;
        Ok(self.swap_bgm_buffer(Some(buffer)))
    }

    /// Installs a pre-decoded BGM buffer without holding any lock during file decoding.
    pub fn swap_bgm_buffer(&mut self, buffer: Option<Arc<AudioBuffer>>) -> f64 {
        let duration = buffer.as_ref().map_or(0.0, |b| b.duration_sec());
        self.send_cmd(AudioCommand::SwapBgm(buffer));
        duration
    }

    pub fn load_bgm_bytes(
        &mut self,
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
    ) -> Result<f64, AudioError> {
        let target_sr = self.output_sample_rate();
        let buffer = decode_audio_bytes(bytes, hint_ext, target_sr)?;
        let duration = buffer.duration_sec();
        self.send_cmd(AudioCommand::SwapBgm(Some(buffer)));
        Ok(duration)
    }

    /// Stops playback and promptly releases the active BGM PCM buffer.
    pub fn unload_bgm(&mut self) {
        let now = host_time_ns();
        self.synthetic.pause(now);
        self.synthetic.seek(0.0, now);
        self.anchor_slot.freeze_paused_at(0.0, now);
        self.send_cmd(AudioCommand::StopAndClearBgm);
        self.flush_commands_if_parked();
        if self.drain_reclaimed_buffers() == 0 && self.stream_info().hardware_backed {
            for _ in 0..10 {
                thread::sleep(Duration::from_millis(2));
                if self.drain_reclaimed_buffers() > 0 {
                    break;
                }
            }
        }
    }

    pub fn load_key_sound_file(&mut self, id: KeySoundId, path: &Path) -> Result<(), AudioError> {
        let target_sr = self.output_sample_rate();
        let buffer = decode_audio_file(path, target_sr)?;
        self.swap_key_sound_buffer(id, Some(buffer));
        Ok(())
    }

    /// Installs a pre-decoded key-sound buffer (decouples disk/codec work from engine lock).
    pub fn swap_key_sound_buffer(&mut self, id: KeySoundId, buffer: Option<Arc<AudioBuffer>>) {
        self.send_cmd(AudioCommand::SwapKeySound { id, buffer });
    }

    pub fn load_slide_hold_loop_file(&mut self, path: &Path) -> Result<(), AudioError> {
        let target_sr = self.output_sample_rate();
        let buffer = decode_slide_hold_loop_file(path, target_sr)?;
        self.swap_slide_hold_loop_buffer(Some(buffer));
        Ok(())
    }

    /// Installs a pre-decoded slide-hold loop buffer (decouples disk/codec work from engine lock).
    pub fn swap_slide_hold_loop_buffer(&mut self, buffer: Option<Arc<AudioBuffer>>) {
        self.send_cmd(AudioCommand::SwapSlideHoldLoop(buffer));
    }

    /// Clears a key-sound slot so future triggers stay silent (used when a pack does not
    /// provide an optional sample such as `miss`).
    pub fn clear_key_sound(&mut self, id: KeySoundId) {
        self.send_cmd(AudioCommand::SwapKeySound { id, buffer: None });
    }

    /// Clears the dedicated slide-hold loop sample so the channel stays silent.
    pub fn clear_slide_hold_loop(&mut self) {
        self.send_cmd(AudioCommand::SwapSlideHoldLoop(None));
    }

    pub fn load_default_synth_key_sounds(&mut self) {
        let sr = self.output_sample_rate();
        for id in KeySoundId::ALL {
            // Ticket 19 Q2: Stage empty-tap SFX must stay silent when no real sample is loaded.
            if id == KeySoundId::Stage {
                continue;
            }
            let buf = synthesize_default_key_sound(sr, id);
            self.send_cmd(AudioCommand::SwapKeySound {
                id,
                buffer: Some(buf),
            });
        }
        let loop_buf = synthesize_slide_hold_loop(sr);
        self.send_cmd(AudioCommand::SwapSlideHoldLoop(Some(loop_buf)));
    }

    pub fn play(&mut self) {
        self.synthetic.play(host_time_ns());
        self.anchor_slot.unfreeze_for_play();
        self.send_cmd(AudioCommand::Play);
    }

    pub fn pause(&mut self) {
        let now = host_time_ns();
        self.synthetic.pause(now);
        self.anchor_slot.freeze_paused(now);
        self.send_cmd(AudioCommand::Pause);
    }

    pub fn seek(&mut self, song_time_sec: f64, bgm_gate_sec: Option<f64>) {
        let now = host_time_ns();
        self.synthetic.seek(song_time_sec, now);
        self.anchor_slot.update_frozen_seek(song_time_sec, now);
        self.send_cmd(AudioCommand::Seek {
            song_time_sec,
            bgm_gate_sec,
        });
    }

    pub fn set_rate(&mut self, rate: f64, mode: PlaybackRateMode) {
        self.synthetic.set_rate(rate, host_time_ns());
        self.send_cmd(AudioCommand::SetRate { rate, mode });
    }

    pub fn set_bgm_volume(&mut self, volume: f32) {
        self.send_cmd(AudioCommand::SetBgmVolume(volume));
    }

    pub fn set_se_volume(&mut self, volume: f32) {
        self.send_cmd(AudioCommand::SetSeVolume(volume));
    }

    pub fn set_key_sound_enabled(&mut self, enabled: bool) {
        self.send_cmd(AudioCommand::SetKeySoundEnabled(enabled));
    }

    pub fn set_user_offset_ms(&mut self, offset_ms: f64) {
        let sec = offset_ms * 1e-3;
        self.synthetic.set_user_offset_sec(sec);
        self.send_cmd(AudioCommand::SetUserOffsetSec(sec));
    }

    pub fn trigger_key_sound(&mut self, id: KeySoundId, gain: f32) {
        self.send_cmd(AudioCommand::TriggerKeySound { id, gain });
    }

    pub fn set_slide_hold_loop(&mut self, active: bool) {
        self.send_cmd(AudioCommand::SetSlideHoldLoop { active });
    }

    pub fn set_metronome(&mut self, enabled: bool, bpm: f64, beats_per_bar: u8) {
        self.send_cmd(AudioCommand::SetMetronome {
            enabled,
            bpm,
            beats_per_bar,
        });
    }

    pub fn drain_reclaimed_buffers(&mut self) -> usize {
        let mut count = 0usize;
        while let Ok(buf) = self.reclaim_rx.pop() {
            drop(buf);
            count += 1;
        }
        count
    }

    pub fn handle_platform_event(&mut self, event: PlatformAudioEvent) {
        if let Some(backend) = self.backend.as_mut() {
            backend.handle_event(event);
        }
    }

    pub fn on_ios_session_updated(&mut self, metrics: IosSessionMetrics) {
        self.handle_platform_event(PlatformAudioEvent::IosSessionUpdated(metrics));
    }

    pub fn on_ios_interruption(&mut self, began: bool, should_resume: bool) {
        self.handle_platform_event(PlatformAudioEvent::IosInterruption {
            began,
            should_resume,
        });
    }

    pub fn on_ios_route_change(&mut self, metrics: IosSessionMetrics) {
        self.handle_platform_event(PlatformAudioEvent::IosRouteChanged(metrics));
    }

    fn send_cmd(&mut self, cmd: AudioCommand) {
        self.drain_reclaimed_buffers();
        let _ = self.cmd_tx.push(cmd);
    }

    fn flush_commands_if_parked(&mut self) {
        if let Some(mixer) = self.parked_mixer.as_mut() {
            let mut silent = [0.0f32; 2];
            mixer.render(&mut silent, host_time_ns(), 0.0);
        }
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
