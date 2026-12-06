//! Platform audio output backends (Android Oboe, iOS CoreAudio RemoteIO, host stub).

use crate::decode::AudioError;
use crate::mixer::AudioMixer;

#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_os = "ios")]
pub mod ios;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod stub;

/// Audio session metrics reported by iOS `AVAudioSession` on activation and route changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IosSessionMetrics {
    pub sample_rate: u32,
    pub io_buffer_sec: f64,
    pub output_latency_sec: f64,
}

/// Platform lifecycle events forwarded from OS audio session observers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlatformAudioEvent {
    IosSessionUpdated(IosSessionMetrics),
    IosInterruption { began: bool, should_resume: bool },
    IosRouteChanged(IosSessionMetrics),
}

/// Diagnostic snapshot describing the active platform audio stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioStreamInfo {
    pub backend_name: String,
    pub sharing_mode: String,
    pub performance_mode: String,
    pub sample_rate: u32,
    pub frames_per_burst: u32,
    pub estimated_latency_ms: f64,
    pub running: bool,
    pub hardware_backed: bool,
    pub reconnect_count: u32,
}

impl Default for AudioStreamInfo {
    fn default() -> Self {
        Self {
            backend_name: "stopped".to_string(),
            sharing_mode: "none".to_string(),
            performance_mode: "none".to_string(),
            sample_rate: 48_000,
            frames_per_burst: 0,
            estimated_latency_ms: 0.0,
            running: false,
            hardware_backed: false,
            reconnect_count: 0,
        }
    }
}

/// Platform output stream handle owning the [`AudioMixer`] while running.
pub trait PlatformBackend: Send {
    fn info(&self) -> AudioStreamInfo;
    fn stop_and_take_mixer(self: Box<Self>) -> Option<AudioMixer>;
    fn handle_event(&mut self, _event: PlatformAudioEvent) {}
}

/// Opens and starts the active platform's native low-latency audio output backend.
pub fn open_platform_backend(
    mixer: AudioMixer,
) -> Result<Box<dyn PlatformBackend>, (AudioError, Box<AudioMixer>)> {
    #[cfg(target_os = "android")]
    {
        android::OboeBackend::open(mixer).map(|b| Box::new(b) as Box<dyn PlatformBackend>)
    }

    #[cfg(target_os = "ios")]
    {
        ios::CoreAudioBackend::open(mixer).map(|b| Box::new(b) as Box<dyn PlatformBackend>)
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        Ok(Box::new(stub::StubBackend::open(mixer)))
    }
}
