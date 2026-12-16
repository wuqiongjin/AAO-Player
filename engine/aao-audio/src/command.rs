//! Lock-free SPSC command protocol and key-sound identifiers for `aao-audio`.

use std::sync::Arc;

use crate::pcm::AudioBuffer;

/// Fixed key-sound slot identifiers covering all BanG Dream / AAO note sounds plus Miss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum KeySoundId {
    Tap = 0,
    Flick = 1,
    Skill = 2,
    Slide = 3,
    Directional1 = 4,
    Directional2 = 5,
    Directional3 = 6,
    Miss = 7,
    Great = 8,
    Good = 9,
    Stage = 10,
    Countdown = 11,
    CountdownFinal = 12,
}

impl KeySoundId {
    pub const COUNT: usize = 13;

    pub const ALL: [KeySoundId; Self::COUNT] = [
        KeySoundId::Tap,
        KeySoundId::Flick,
        KeySoundId::Skill,
        KeySoundId::Slide,
        KeySoundId::Directional1,
        KeySoundId::Directional2,
        KeySoundId::Directional3,
        KeySoundId::Miss,
        KeySoundId::Great,
        KeySoundId::Good,
        KeySoundId::Stage,
        KeySoundId::Countdown,
        KeySoundId::CountdownFinal,
    ];

    #[inline]
    pub const fn as_index(self) -> usize {
        self as u8 as usize
    }

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Tap),
            1 => Some(Self::Flick),
            2 => Some(Self::Skill),
            3 => Some(Self::Slide),
            4 => Some(Self::Directional1),
            5 => Some(Self::Directional2),
            6 => Some(Self::Directional3),
            7 => Some(Self::Miss),
            8 => Some(Self::Great),
            9 => Some(Self::Good),
            10 => Some(Self::Stage),
            11 => Some(Self::Countdown),
            12 => Some(Self::CountdownFinal),
            _ => None,
        }
    }
}

/// Strategy used when `playback_rate != 1.0` (e.g. practice mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum PlaybackRateMode {
    /// Zero-extra-latency fractional resampling (pitch scales with rate, matching Sonolus).
    #[default]
    Varispeed = 0,
    /// Extension seam reserved for future pitch-preserving time-stretch.
    /// Currently uses [`PlaybackRateMode::Varispeed`] with zero extra clock latency.
    PreservePitch = 1,
}

/// Real-time commands transferred from control/gameplay threads to the audio callback via SPSC queue.
#[derive(Debug, Clone)]
pub enum AudioCommand {
    Play,
    Pause,
    /// Seeks the master clock to `song_time_sec` (may be negative for leading silence pre-roll).
    ///
    /// When `bgm_gate_sec` is `Some(gate)`, BGM output remains silent until the clock reaches
    /// `gate.max(0.0)`, enabling practice-mode mid-song starts with a silent approach window.
    Seek {
        song_time_sec: f64,
        bgm_gate_sec: Option<f64>,
    },
    SetRate {
        rate: f64,
        mode: PlaybackRateMode,
    },
    SetBgmVolume(f32),
    SetSeVolume(f32),
    SetKeySoundEnabled(bool),
    /// Sets user audio offset in seconds (`+sec` compensates later output / shifts judgement later).
    SetUserOffsetSec(f64),
    /// Triggers one key-sound voice immediately on the audio callback thread.
    TriggerKeySound {
        id: KeySoundId,
        gain: f32,
    },
    /// Controls the dedicated slide-hold looping voice channel (with click-free fade-in/out).
    SetSlideHoldLoop {
        active: bool,
    },
    /// Configures the built-in calibration metronome (used by ticket 06 auto offset calibration).
    SetMetronome {
        enabled: bool,
        bpm: f64,
        beats_per_bar: u8,
    },
    /// Atomically swaps the BGM buffer; any previous `Arc<AudioBuffer>` is pushed to the
    /// lock-free reclaim queue so the RT audio thread never frees memory.
    SwapBgm(Option<Arc<AudioBuffer>>),
    /// Stops playback and releases the current BGM buffer to the reclaim queue.
    StopAndClearBgm,
    /// Swaps a pre-decoded key-sound sample buffer for `id`.
    SwapKeySound {
        id: KeySoundId,
        buffer: Option<Arc<AudioBuffer>>,
    },
    /// Swaps the dedicated slide-hold loop sample buffer.
    SwapSlideHoldLoop(Option<Arc<AudioBuffer>>),
}
