//! Runtime rendering configuration and discrete safe-area insets.

use aao_judge::{FlickSwipeMode, JudgeConfig, JudgePreset, SlideRuleMode};
use serde::{Deserialize, Serialize};

/// Display safe-area insets in physical surface pixels (passed discretely on layout/rotation).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeInsetsPx {
    #[serde(default)]
    pub left: f32,
    #[serde(default)]
    pub top: f32,
    #[serde(default)]
    pub right: f32,
    #[serde(default)]
    pub bottom: f32,
}

impl SafeInsetsPx {
    pub fn sanitized(self) -> Self {
        let clean = |v: f32| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        Self {
            left: clean(self.left),
            top: clean(self.top),
            right: clean(self.right),
            bottom: clean(self.bottom),
        }
    }
}

/// Gameplay renderer configuration (shared across ticket 04 and pre-wired for ticket 06).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderConfig {
    /// Note scroll speed setting (1.0..=15.9, default 9.5).
    #[serde(default = "default_note_speed")]
    pub note_speed: f32,
    /// Note scale factor (0.5..=2.0, default 1.0).
    #[serde(default = "default_note_size")]
    pub note_size: f32,
    /// Horizontal lane-width multiplier over the calibrated tier constant (0.85..=1.25, default 1.0).
    #[serde(default = "default_lane_width_scale")]
    pub lane_width_scale: f32,
    /// Absolute judgement-line depth (`y / H`, 0.65..=0.90). `None` keeps the calibrated tier default
    /// (tablet `0.758`, phone `0.777`).
    #[serde(default)]
    pub judgement_line_y: Option<f32>,
    /// Mirror chart horizontally across center lane 3 (lanes 0..6 flip to 6..0).
    #[serde(default)]
    pub mirror: bool,
    /// Built-in M0 Auto visual playback mode (before ticket 05 judgement engine lands).
    #[serde(default = "default_true")]
    pub auto_play: bool,
    /// Whether Auto mode also triggers key sounds via `aao-audio`.
    #[serde(default = "default_true")]
    pub auto_key_sounds: bool,
    /// Show lightweight in-GPU debug HUD (FPS, active touch pointers, historical sample count).
    #[serde(default = "default_true")]
    pub show_debug_hud: bool,
    /// Pre-wired for ticket 06: slide band opacity (0.0..=1.0, default 0.8).
    #[serde(default = "default_slide_opacity")]
    pub slide_opacity: f32,
    /// Pre-wired for ticket 06: background brightness multiplier (0.0..=1.0, default 1.0).
    #[serde(default = "default_bg_brightness")]
    pub bg_brightness: f32,
    /// Pre-wired for ticket 06: draw simultaneous-hit connector lines (default true).
    #[serde(default = "default_true")]
    pub simultaneous_click_lines: bool,
    /// Current player life (0..=max_life, default 1000; driven by judgement engine or debug override).
    #[serde(default = "default_life")]
    pub life: u32,
    /// Maximum player life (default 1000).
    #[serde(default = "default_life")]
    pub max_life: u32,
    /// Ticket 05: judgement window preset (`comfortable` | `official` | `strict`).
    #[serde(default)]
    pub judge_preset: JudgePreset,
    /// Ticket 05: adjacent-lane anti-steal optimization (default `true`).
    #[serde(default = "default_true")]
    pub adjacent_lane_anti_steal: bool,
    /// Ticket 05: display `FAST / SLOW` indicator on `GREAT / GOOD / BAD` (default `true`).
    #[serde(default = "default_true")]
    pub show_fast_slow: bool,
    /// Ticket 05: invincible / lock-HP toggle (prevents life loss and classifies run as practice).
    #[serde(default)]
    pub invincible: bool,
    /// Ticket 05: explicit practice mode toggle.
    #[serde(default)]
    pub practice_mode: bool,
    /// Ticket 05: mid-song start timestamp in seconds (`0.0` for normal start).
    #[serde(default)]
    pub start_seconds: f64,
    /// Ticket 05: slide tracking rule mode (V1 default `officialSingleFinger`).
    #[serde(default)]
    pub slide_rule_mode: SlideRuleMode,
    /// Ticket 05: flick activation rule mode (V1 default `freshTouchOnly`).
    #[serde(default)]
    pub flick_swipe_mode: FlickSwipeMode,
}

/// Calibrated judgement-line range: narrower than the official uncertainty band on purpose, so the
/// slider cannot be pushed into a state that looks more broken than the default.
pub const JUDGEMENT_LINE_Y_MIN: f32 = 0.65;
pub const JUDGEMENT_LINE_Y_MAX: f32 = 0.90;
pub const LANE_WIDTH_SCALE_MIN: f32 = 0.85;
pub const LANE_WIDTH_SCALE_MAX: f32 = 1.25;
pub const MAX_LIFE: u32 = 1000;

const fn default_note_speed() -> f32 {
    9.5
}
const fn default_note_size() -> f32 {
    1.0
}
const fn default_lane_width_scale() -> f32 {
    1.0
}
const fn default_slide_opacity() -> f32 {
    0.8
}
const fn default_bg_brightness() -> f32 {
    1.0
}
const fn default_true() -> bool {
    true
}
const fn default_life() -> u32 {
    MAX_LIFE
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            note_speed: default_note_speed(),
            note_size: default_note_size(),
            lane_width_scale: default_lane_width_scale(),
            judgement_line_y: None,
            mirror: false,
            auto_play: true,
            auto_key_sounds: true,
            show_debug_hud: true,
            slide_opacity: default_slide_opacity(),
            bg_brightness: default_bg_brightness(),
            simultaneous_click_lines: true,
            life: default_life(),
            max_life: default_life(),
            judge_preset: JudgePreset::default(),
            adjacent_lane_anti_steal: true,
            show_fast_slow: true,
            invincible: false,
            practice_mode: false,
            start_seconds: 0.0,
            slide_rule_mode: SlideRuleMode::default(),
            flick_swipe_mode: FlickSwipeMode::default(),
        }
    }
}

impl RenderConfig {
    pub fn sanitized(self) -> Self {
        let clamp_finite = |v: f32, lo: f32, hi: f32, fallback: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                fallback
            }
        };
        Self {
            note_speed: clamp_finite(self.note_speed, 1.0, 15.9, default_note_speed()),
            note_size: clamp_finite(self.note_size, 0.5, 2.0, default_note_size()),
            lane_width_scale: clamp_finite(
                self.lane_width_scale,
                LANE_WIDTH_SCALE_MIN,
                LANE_WIDTH_SCALE_MAX,
                default_lane_width_scale(),
            ),
            judgement_line_y: self.judgement_line_y.and_then(|v| {
                v.is_finite()
                    .then(|| v.clamp(JUDGEMENT_LINE_Y_MIN, JUDGEMENT_LINE_Y_MAX))
            }),
            mirror: self.mirror,
            auto_play: self.auto_play,
            auto_key_sounds: self.auto_key_sounds,
            show_debug_hud: self.show_debug_hud,
            slide_opacity: clamp_finite(self.slide_opacity, 0.0, 1.0, default_slide_opacity()),
            bg_brightness: clamp_finite(self.bg_brightness, 0.0, 1.0, default_bg_brightness()),
            simultaneous_click_lines: self.simultaneous_click_lines,
            life: self.life.min(self.max_life.max(1)),
            max_life: self.max_life.max(1),
            judge_preset: self.judge_preset,
            adjacent_lane_anti_steal: self.adjacent_lane_anti_steal,
            show_fast_slow: self.show_fast_slow,
            invincible: self.invincible,
            practice_mode: self.practice_mode,
            start_seconds: if self.start_seconds.is_finite() && self.start_seconds > 0.0 {
                self.start_seconds
            } else {
                0.0
            },
            slide_rule_mode: self.slide_rule_mode,
            flick_swipe_mode: self.flick_swipe_mode,
        }
    }

    #[inline]
    pub fn judge_config(self) -> JudgeConfig {
        JudgeConfig {
            preset: self.judge_preset,
            adjacent_lane_anti_steal: self.adjacent_lane_anti_steal,
            show_fast_slow: self.show_fast_slow,
            invincible: self.invincible,
            practice_mode: self.practice_mode,
            start_seconds: self.start_seconds,
            slide_rule_mode: self.slide_rule_mode,
            flick_swipe_mode: self.flick_swipe_mode,
        }
        .sanitized()
    }
}
