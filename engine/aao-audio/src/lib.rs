//! Low-latency audio master clock, decoder, resampler, lock-free mixer, and native backends (`aao-audio`).

pub mod backend;
pub mod clock;
pub mod command;
pub mod decode;
pub mod engine;
pub mod mixer;
pub mod pcm;

pub use backend::{AudioStreamInfo, IosSessionMetrics, PlatformAudioEvent};
pub use clock::{ClockAnchor, ClockAnchorSlot, SyntheticClock, host_time_ns, warm_host_clock};
pub use command::{AudioCommand, KeySoundId, PlaybackRateMode};
pub use decode::{AudioError, decode_audio_bytes, decode_audio_file, decode_slide_hold_loop_file};
pub use engine::AudioEngine;
pub use mixer::{AudioMixer, MAX_VOICES, MixerChannels, StereoOutput, create_mixer_channels};
pub use pcm::{
    AudioBuffer, prepare_seamless_hold_loop, resample_stereo_interleaved, synthesize_default_key_sound,
    synthesize_metronome_tick, synthesize_slide_hold_loop,
};

pub const CRATE_NAME: &str = "aao-audio";
