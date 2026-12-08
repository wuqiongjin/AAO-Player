//! Runtime rendering configuration and discrete safe-area insets.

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
    /// Horizontal lane-width scale (0.5..=1.5, default 1.0).
    #[serde(default = "default_lane_width_scale")]
    pub lane_width_scale: f32,
    /// Vertical judgement-line offset as fraction of viewport height (-0.15..=0.15, default 0.0).
    #[serde(default)]
    pub judgement_line_y_offset: f32,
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
}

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

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            note_speed: default_note_speed(),
            note_size: default_note_size(),
            lane_width_scale: default_lane_width_scale(),
            judgement_line_y_offset: 0.0,
            mirror: false,
            auto_play: true,
            auto_key_sounds: true,
            show_debug_hud: true,
            slide_opacity: default_slide_opacity(),
            bg_brightness: default_bg_brightness(),
            simultaneous_click_lines: true,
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
                0.5,
                1.5,
                default_lane_width_scale(),
            ),
            judgement_line_y_offset: clamp_finite(self.judgement_line_y_offset, -0.15, 0.15, 0.0),
            mirror: self.mirror,
            auto_play: self.auto_play,
            auto_key_sounds: self.auto_key_sounds,
            show_debug_hud: self.show_debug_hud,
            slide_opacity: clamp_finite(self.slide_opacity, 0.0, 1.0, default_slide_opacity()),
            bg_brightness: clamp_finite(self.bg_brightness, 0.0, 1.0, default_bg_brightness()),
            simultaneous_click_lines: self.simultaneous_click_lines,
        }
    }
}
