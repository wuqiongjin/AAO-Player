//! Host / non-mobile stub backend (used for desktop tests and synthetic fallback).

use crate::backend::{AudioStreamInfo, PlatformBackend};
use crate::mixer::AudioMixer;

pub struct StubBackend {
    mixer: Option<AudioMixer>,
    sample_rate: u32,
}

impl StubBackend {
    pub fn open(mixer: AudioMixer) -> Self {
        let sample_rate = mixer.output_sample_rate();
        Self {
            mixer: Some(mixer),
            sample_rate,
        }
    }
}

impl PlatformBackend for StubBackend {
    fn info(&self) -> AudioStreamInfo {
        AudioStreamInfo {
            backend_name: "synthetic".to_string(),
            sharing_mode: "none".to_string(),
            performance_mode: "none".to_string(),
            sample_rate: self.sample_rate,
            frames_per_burst: 240,
            estimated_latency_ms: 0.0,
            running: true,
            hardware_backed: false,
            reconnect_count: 0,
        }
    }

    fn stop_and_take_mixer(mut self: Box<Self>) -> Option<AudioMixer> {
        self.mixer.take()
    }
}
