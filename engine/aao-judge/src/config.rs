//! Judgement window presets, configuration, viewport geometry, and grade/achievement types.
//!
//! Aligned with `docs/adr/0002-核心判定规则与预设体系.md` (BanG Dream! official 5-tier rules
//! + 3 judgement presets + future extension seams).

use aao_chart::{Direction, RuleProfile};
use serde::{Deserialize, Serialize};

/// Maximum player life (no skill heal in M1).
pub const MAX_LIFE: u32 = 1000;
/// Half-width of horizontal hitbox around a note lane in lane units (`sonolus-bandori-engine`).
pub const ADJACENT_LANE_HALF_WIDTH: f32 = 1.175;
/// Adjacent-lane anti-steal chord bucket threshold in physical milliseconds (~1 frame at 60fps).
pub const ANTI_STEAL_CHORD_WINDOW_MS: f64 = 16.0;
/// Normal `Flick` & `SlideEndFlick` swipe displacement threshold in lane widths (`0.30 * lane_w`).
pub const FLICK_SWIPE_THRESHOLD_LANES: f32 = 0.30;
/// `Directional` forward horizontal projection threshold in lane widths (`0.25 * lane_w`, width-independent).
pub const DIRECTIONAL_FORWARD_THRESHOLD_LANES: f32 = 0.25;
/// `Directional` reverse horizontal projection immediate-MISS threshold (`-0.45 * lane_w`).
pub const DIRECTIONAL_WRONG_DIR_THRESHOLD_LANES: f32 = 0.45;
/// Minimum physical completion grace after `Down` for `Flick` / `Directional` notes (`80ms`).
pub const FLICK_POST_DOWN_GRACE_SEC: f64 = 0.080;

/// Judgement timing preset (`ADR-0002 §2.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JudgePreset {
    /// Default comfortable mobile timing: `±50 / ±95 / ±125 / ±150ms`, slide late `+200ms`.
    #[default]
    Comfortable,
    /// Official BanG Dream! (Garupa) timing: `±42 / ±83 / ±117 / ±133ms`, slide late `+200ms`.
    Official,
    /// Strict accuracy timing: `±33 / ±67 / ±100 / ±125ms`, slide late `+150ms`.
    Strict,
}

impl JudgePreset {
    #[inline]
    pub const fn windows(self) -> JudgeWindows {
        match self {
            Self::Comfortable => JudgeWindows {
                perfect_ms: 50.0,
                great_ms: 95.0,
                good_ms: 125.0,
                bad_ms: 150.0,
                slide_late_ms: 200.0,
            },
            Self::Official => JudgeWindows {
                perfect_ms: 42.0,
                great_ms: 83.0,
                good_ms: 117.0,
                bad_ms: 133.0,
                slide_late_ms: 200.0,
            },
            Self::Strict => JudgeWindows {
                perfect_ms: 33.0,
                great_ms: 67.0,
                good_ms: 100.0,
                bad_ms: 125.0,
                slide_late_ms: 150.0,
            },
        }
    }
}

/// Physical-time judgement windows in milliseconds (all positive magnitudes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JudgeWindows {
    pub perfect_ms: f64,
    pub great_ms: f64,
    pub good_ms: f64,
    pub bad_ms: f64,
    pub slide_late_ms: f64,
}

impl JudgeWindows {
    /// Evaluates symmetric 5-tier timing from `|dt_real_ms|`. Returns `None` if outside `bad_ms`.
    #[inline]
    pub fn grade_five_tier(self, abs_dt_ms: f64) -> Option<JudgeGrade> {
        if abs_dt_ms <= self.perfect_ms {
            Some(JudgeGrade::Perfect)
        } else if abs_dt_ms <= self.great_ms {
            Some(JudgeGrade::Great)
        } else if abs_dt_ms <= self.good_ms {
            Some(JudgeGrade::Good)
        } else if abs_dt_ms <= self.bad_ms {
            Some(JudgeGrade::Bad)
        } else {
            None
        }
    }
}

/// Official BanG Dream! 5-tier judgement grade (`ADR-0002 §1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JudgeGrade {
    Perfect,
    Great,
    Good,
    Bad,
    Miss,
}

impl JudgeGrade {
    #[inline]
    pub const fn keeps_combo(self) -> bool {
        matches!(self, Self::Perfect | Self::Great)
    }

    #[inline]
    pub const fn life_penalty(self) -> u32 {
        match self {
            Self::Bad => 50,
            Self::Miss => 100,
            Self::Perfect | Self::Great | Self::Good => 0,
        }
    }

    /// Score weight in tenths (`1.0 / 0.8 / 0.5 / 0.1 / 0.0`) for exact integer-scaled normalization.
    #[inline]
    pub const fn score_weight_tenths(self) -> u64 {
        match self {
            Self::Perfect => 10,
            Self::Great => 8,
            Self::Good => 5,
            Self::Bad => 1,
            Self::Miss => 0,
        }
    }

    #[inline]
    pub const fn is_hit(self) -> bool {
        !matches!(self, Self::Miss)
    }
}

/// Early/Late indicator displayed for `GREAT / GOOD / BAD` (`ADR-0002 §6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimingBias {
    Fast,
    Slow,
}

/// End-of-song achievement ranking (`AP > FC > CLEAR > FAIL`, `ADR-0002 §1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Achievement {
    AllPerfect,
    FullCombo,
    Clear,
    Fail,
}

/// Slide finger-tracking rule mode (V1 implements `OfficialSingleFinger`; others are reserved seams).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlideRuleMode {
    /// Official Garupa finger-bound slides (1 finger max 1 slide; mid-band drift tolerated).
    #[default]
    OfficialSingleFinger,
    /// Future extension seam: multi-finger lane-zone occupancy.
    MultiFingerZone,
    /// Future extension seam: no tail release judgement.
    NoTailRelease,
}

/// Flick swipe activation mode (V1 implements `FreshTouchOnly`; `AllowSlideThrough` is a reserved seam).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlickSwipeMode {
    /// Official Garupa: standalone `Flick` / `Directional` require a fresh `Down` event.
    #[default]
    FreshTouchOnly,
    /// Future extension seam: allow unbound held finger to swipe across consecutive flicks.
    AllowSlideThrough,
}

/// Serializable rule profile tag matching `aao_chart::RuleProfile` for `JudgeSessionResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JudgeRuleProfile {
    #[default]
    Aao,
    BestdoriStandard,
}

impl From<RuleProfile> for JudgeRuleProfile {
    fn from(value: RuleProfile) -> Self {
        match value {
            RuleProfile::Aao => Self::Aao,
            RuleProfile::BestdoriStandard => Self::BestdoriStandard,
        }
    }
}

/// Runtime judgement configuration (`ADR-0002`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeConfig {
    #[serde(default)]
    pub preset: JudgePreset,
    /// Default `true`: prevents adjacent-lane stealing when notes are `> 16ms` apart (with on-lane PERFECT guard).
    #[serde(default = "default_true")]
    pub adjacent_lane_anti_steal: bool,
    /// Default `true`: display `FAST / SLOW` indicator for `GREAT / GOOD / BAD`.
    #[serde(default = "default_true")]
    pub show_fast_slow: bool,
    /// Invincible / lock-HP toggle (prevents HP loss and classifies session as practice mode).
    #[serde(default)]
    pub invincible: bool,
    /// Explicit practice mode toggle (also implied automatically by `playback_rate != 1.0`, `start_seconds > 0`, or `invincible`).
    #[serde(default)]
    pub practice_mode: bool,
    /// Mid-song start timestamp in seconds (`0.0` for normal start).
    #[serde(default)]
    pub start_seconds: f64,
    #[serde(default)]
    pub slide_rule_mode: SlideRuleMode,
    #[serde(default)]
    pub flick_swipe_mode: FlickSwipeMode,
}

const fn default_true() -> bool {
    true
}

impl Default for JudgeConfig {
    fn default() -> Self {
        Self {
            preset: JudgePreset::Comfortable,
            adjacent_lane_anti_steal: true,
            show_fast_slow: true,
            invincible: false,
            practice_mode: false,
            start_seconds: 0.0,
            slide_rule_mode: SlideRuleMode::OfficialSingleFinger,
            flick_swipe_mode: FlickSwipeMode::FreshTouchOnly,
        }
    }
}

impl JudgeConfig {
    pub fn sanitized(self) -> Self {
        Self {
            start_seconds: if self.start_seconds.is_finite() && self.start_seconds > 0.0 {
                self.start_seconds
            } else {
                0.0
            },
            ..self
        }
    }

    #[inline]
    pub fn is_practice(&self, playback_rate: f64) -> bool {
        self.practice_mode
            || self.invincible
            || self.start_seconds > 1e-4
            || (playback_rate - 1.0).abs() > 1e-4
    }
}

/// Physical-pixel playfield geometry passed to `JudgeEngine::step` each frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JudgeViewport {
    pub surface_w: f32,
    pub surface_h: f32,
    pub center_x: f32,
    pub lane_width: f32,
    pub hud_bottom_y: f32,
    pub mirror: bool,
}

impl JudgeViewport {
    #[inline]
    pub fn valid_min_y(&self) -> f32 {
        self.hud_bottom_y.max(self.surface_h * 0.25)
    }

    #[inline]
    pub fn is_valid_down_y(&self, y_px: f32) -> bool {
        y_px.is_finite() && y_px >= self.valid_min_y() && y_px <= self.surface_h + 1.0
    }

    /// Maps physical pixel X to continuous visual lane coordinate (`3.0` = center lane).
    #[inline]
    pub fn touch_lane(&self, x_px: f32) -> f32 {
        let lw = self.lane_width.max(1.0);
        3.0 + (x_px - self.center_x) / lw
    }

    /// Applies runtime mirror flip to a chart lane (`6.0 - lane` when mirrored).
    #[inline]
    pub fn effective_lane(&self, chart_lane: f64) -> f32 {
        let lane = if self.mirror { 6.0 - chart_lane } else { chart_lane };
        lane as f32
    }

    /// Applies runtime mirror flip to a `Directional` note's swipe direction.
    #[inline]
    pub fn effective_direction(&self, dir: Direction) -> Direction {
        if self.mirror { dir.mirrored() } else { dir }
    }

    /// Evaluates horizontal hitbox containment and lateral distance (in lane units) for a note
    /// occupying effective lane interval `[eff_min, eff_max]`, with edge clamping for out-of-range lanes.
    #[inline]
    pub fn hitbox_distance(&self, touch_lane: f32, eff_min: f32, eff_max: f32) -> Option<f32> {
        let lo_raw = eff_min.min(eff_max);
        let hi_raw = eff_min.max(eff_max);
        let core_lo = lo_raw.clamp(0.0, 6.0);
        let core_hi = hi_raw.clamp(0.0, 6.0);
        let hit_lo = if lo_raw < 0.0 {
            f32::NEG_INFINITY
        } else {
            core_lo - ADJACENT_LANE_HALF_WIDTH
        };
        let hit_hi = if hi_raw > 6.0 {
            f32::INFINITY
        } else {
            core_hi + ADJACENT_LANE_HALF_WIDTH
        };
        if touch_lane < hit_lo || touch_lane > hit_hi {
            return None;
        }
        let dist = if touch_lane < core_lo {
            if lo_raw < 0.0 { 0.0 } else { core_lo - touch_lane }
        } else if touch_lane > core_hi {
            if hi_raw > 6.0 { 0.0 } else { touch_lane - core_hi }
        } else {
            0.0
        };
        Some(dist)
    }
}
