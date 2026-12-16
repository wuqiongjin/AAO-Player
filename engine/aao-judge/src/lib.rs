//! Deterministic, zero-allocation multi-touch judgement engine (`ADR-0002`).

pub mod config;
pub mod engine;
pub mod touch;

pub use config::{
    ADJACENT_LANE_HALF_WIDTH, ANTI_STEAL_CHORD_WINDOW_MS, Achievement,
    DIRECTIONAL_FORWARD_THRESHOLD_LANES, DIRECTIONAL_WRONG_DIR_THRESHOLD_LANES,
    FLICK_POST_DOWN_GRACE_SEC, FLICK_SWIPE_THRESHOLD_LANES, FlickSwipeMode, JudgeConfig,
    JudgeGrade, JudgePreset, JudgeRuleProfile, JudgeViewport, JudgeWindows, MAX_LIFE,
    SlideRuleMode, TimingBias,
};
pub use engine::{
    ActiveHoldVisual, EMPTY_TAP_RETENTION_SEC, EmptyTapEvent, HIT_EFFECT_RETENTION_SEC,
    HitEffectEvent, JudgeAudioEvent, JudgeEngine, MAX_SNAPSHOT_EMPTY_TAPS,
    JudgeRenderSnapshot, JudgeSessionResult, LastJudgeDisplay, MAX_SNAPSHOT_ACTIVE_HOLDS,
    MAX_SNAPSHOT_HIT_EFFECTS, key_sound_for_grade,
};
pub use touch::{
    ActiveTouch, ActiveTouchTracker, MAX_ACTIVE_TOUCHES, TOUCH_QUEUE_CAPACITY, TouchConsumer,
    TouchEvent, TouchPhase, TouchProducer, create_touch_channel,
};

pub const CRATE_NAME: &str = "aao-judge";
