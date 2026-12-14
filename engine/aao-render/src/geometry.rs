//! Phone (19.5:9 / 20:9) and tablet (4:3 / 3:2) adaptive stage projection and BanG Dream approach model.
//!
//! Aligned with the calibrated official layout (see `docs/research/official-stage-geometry.md`)
//! and superseding the old `0.82 H` heuristic from Ticket 04 Q1:
//! - Background fills the entire viewport via `cover` (zero black bars).
//! - Official ships **two layouts**; the tier is chosen by `W / H` at `1.75`:
//!   tablet `line_y = 0.758 H`, `lane_w = 11.56% W`; phone `line_y = 0.777 H`, `lane_w = 8.72% W`.
//!   The tablet lane ratio equals `154 / 1334`, i.e. the design surface laid out 1:1.
//! - Lane lines still converge on the vanishing point `(center_x, 0)` so `bg_line_rhythm.png`
//!   (which has the 7-lane dividers baked in) stays collinear with note paths at every approach `A`.
//! - Field image spans from that vanishing point down to the judgement line, so the baked dividers
//!   stay collinear with note paths at every approach `A`; play line height follows its own texture
//!   aspect.
//! - Approach formula matches `sonolus-bandori-engine` piecewise duration and consumes
//!   `TimeScaleTimeline`'s `visual_distance` from day 1.

use crate::config::{RenderConfig, SafeInsetsPx};

pub const DESIGN_W: f32 = 1334.0;
pub const DESIGN_H: f32 = 750.0;
pub const LANE_DESIGN_W: f32 = 154.0;
pub const SIM_LANES: usize = 7;
pub const SIM_CENTER_LANE: f32 = 3.0;

/// Aspect-ratio threshold splitting the two official layouts (`W / H`).
pub const TIER_ASPECT_BREAK: f32 = 1.75;
/// Judgement line depth as a fraction of viewport height.
pub const LINE_RATIO_TABLET: f32 = 0.758;
/// Phone tier is provisional (two samples, ±2%); see the research doc §4.
pub const LINE_RATIO_PHONE: f32 = 0.777;
/// Lane width as a fraction of viewport width.
pub const LANE_RATIO_W_TABLET: f32 = LANE_DESIGN_W / DESIGN_W;
/// Phone tier is provisional (two samples, ±2%); see the research doc §4.
pub const LANE_RATIO_W_PHONE: f32 = 0.0872;

/// Field image width in units of the 7-lane span (`1160 / (7 × 154)`).
///
/// Anchoring to the lane span rather than the design surface is what keeps the lane dividers baked
/// into `bg_line_rhythm.png` exactly on top of the rendered note paths on **both** tiers: the phone
/// tier narrows lanes below the design ratio, so a design-surface-relative field image would be ~6%
/// too wide there. On tablets the two definitions coincide.
pub const FIELD_IMAGE_LANE_SPAN: f32 = 1160.0 / (LANE_DESIGN_W * SIM_LANES as f32);
/// Play line width in units of the 7-lane span (`1800 / (7 × 154)`).
pub const PLAY_LINE_LANE_SPAN: f32 = 1800.0 / (LANE_DESIGN_W * SIM_LANES as f32);
/// Fallback aspect (`h / w`) when the play line texture dimensions are unknown.
pub const PLAY_LINE_ASPECT_FALLBACK: f32 = 38.0 / 1800.0;

pub const SIM_NOTE_W_RATIO: f32 = 1.35;
pub const NOTE_MAIN_DESIGN_W: f32 = 36.0;
pub const NOTE_DIR_DESIGN_W: f32 = 45.0;
pub const SIM_SPRITE_ASPECT_FALLBACK: f32 = 120.0 / 308.0;

pub const APPROACH_FLOOR: f64 = 0.05;
pub const APPROACH_RANGE: f64 = 0.95;
pub const APPROACH_BASE: f64 = 1.1;
pub const APPROACH_EXP: f64 = 50.0;
pub const APPROACH_MIN_SECONDS: f64 = 0.1;

/// Effect durations aligned with AAO Editor `simGeometry.ts`.
pub const SIM_LANE_FLASH_DURATION: f64 = 0.2;
pub const SIM_LANE_FLASH_ALPHA: f32 = 0.5;
pub const SIM_SPRITE_EFFECT_DURATION: f64 = 0.6;
pub const SIM_HOLD_RING_SQUASH: f32 = 2.0 / 3.0;

/// Screen-space rectangle in physical surface pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl ScreenRect {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
}

/// Texture height/width ratio, falling back when the texture dimensions are unknown.
#[inline]
fn texture_aspect(tex_w: u32, tex_h: u32, fallback: f32) -> f32 {
    if tex_w > 0 && tex_h > 0 { tex_h as f32 / tex_w as f32 } else { fallback }
}

/// Official layout tier. The two tables must not be interpolated: no sample exists between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageTier {
    Tablet,
    Phone,
}

impl StageTier {
    /// Picks the tier from the physical surface size (`W / H`).
    #[inline]
    pub fn from_size(surface_w: f32, surface_h: f32) -> Self {
        let (w, h) = (surface_w.max(1.0), surface_h.max(1.0));
        if w / h >= TIER_ASPECT_BREAK { Self::Phone } else { Self::Tablet }
    }

    /// Default judgement line depth (`y / H`).
    #[inline]
    pub const fn line_ratio(self) -> f32 {
        match self {
            Self::Tablet => LINE_RATIO_TABLET,
            Self::Phone => LINE_RATIO_PHONE,
        }
    }

    /// Lane width as a fraction of viewport width.
    #[inline]
    pub const fn lane_ratio_w(self) -> f32 {
        match self {
            Self::Tablet => LANE_RATIO_W_TABLET,
            Self::Phone => LANE_RATIO_W_PHONE,
        }
    }
}

/// Pre-computed per-frame stage geometry in physical surface pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldMetrics {
    pub surface_w: f32,
    pub surface_h: f32,
    /// Layout tier picked from `W / H`.
    pub tier: StageTier,
    /// Horizontal design-surface scale `min(H/750, W/1334)`.
    pub scale_x: f32,
    /// Effective centered design surface width `1334 * scale_x`.
    pub design_w: f32,
    /// Effective centered design surface height `750 * scale_x`.
    pub design_h: f32,
    /// Horizontal lane width at the judgement line (`tier.lane_ratio_w() * W * lane_width_scale`).
    pub lane_width: f32,
    /// Judgement line Y in physical surface pixels (`judgement_line_ratio * H`).
    pub lane_height: f32,
    /// Effective judgement line depth (`lane_height / H`), after the absolute override.
    pub judgement_line_ratio: f32,
    /// Horizontal vanishing-point center (`surface_w / 2`).
    pub center_x: f32,
    /// Lane-width scale from config.
    pub lane_width_scale: f32,
    /// Note scale factor from config.
    pub note_size: f32,
    /// Mirror flag from config.
    pub mirror: bool,
}

impl FieldMetrics {
    pub fn compute(surface_w: u32, surface_h: u32, config: RenderConfig) -> Self {
        let cfg = config.sanitized();
        let w = (surface_w.max(1)) as f32;
        let h = (surface_h.max(1)) as f32;
        let scale_x = (h / DESIGN_H).min(w / DESIGN_W);
        let design_w = DESIGN_W * scale_x;
        let design_h = DESIGN_H * scale_x;
        let tier = StageTier::from_size(w, h);
        let lane_width = tier.lane_ratio_w() * w * cfg.lane_width_scale;
        let judgement_line_ratio = cfg.judgement_line_y.unwrap_or_else(|| tier.line_ratio());
        let lane_height = judgement_line_ratio * h;
        Self {
            surface_w: w,
            surface_h: h,
            tier,
            scale_x,
            design_w,
            design_h,
            lane_width,
            lane_height,
            judgement_line_ratio,
            center_x: w * 0.5,
            lane_width_scale: cfg.lane_width_scale,
            note_size: cfg.note_size,
            mirror: cfg.mirror,
        }
    }

    /// Applies horizontal mirror when enabled (`lane -> 6 - lane`).
    #[inline]
    pub fn effective_lane(&self, lane: f64) -> f64 {
        if self.mirror { 6.0 - lane } else { lane }
    }

    /// Screen X of `lane` center at approach factor `a`.
    #[inline]
    pub fn lane_center_x(&self, lane: f64, a: f64) -> f32 {
        let eff = self.effective_lane(lane) as f32;
        self.center_x + (eff - SIM_CENTER_LANE) * self.lane_width * (a as f32)
    }

    /// Screen X of an already-mirrored visual lane coordinate at approach factor `a`.
    #[inline]
    pub fn visual_lane_center_x(&self, visual_lane: f32, a: f32) -> f32 {
        self.center_x + (visual_lane - SIM_CENTER_LANE) * self.lane_width * a
    }

    /// Screen Y at approach factor `a` (`a = 1.0` sits on the judgement line).
    #[inline]
    pub fn field_y(&self, a: f64) -> f32 {
        self.lane_height * (a as f32)
    }

    /// Half-width of a slide band at approach factor `a`.
    #[inline]
    pub fn band_half_width(&self, a: f64) -> f32 {
        0.5 * self.lane_width * self.note_size * (a as f32)
    }

    /// Outer left/right screen X bounds of lanes `0..=6` at the judgement line (`a = 1.0`).
    #[inline]
    pub fn track_bounds_at_judgement(&self) -> (f32, f32) {
        let half_span = 3.5 * self.lane_width;
        (self.center_x - half_span, self.center_x + half_span)
    }

    /// Maps a physical-pixel touch X coordinate to a visual lane index `0..=6` (or `None` if far outside).
    pub fn visual_lane_at_x_px(&self, x_px: f32) -> Option<usize> {
        if self.lane_width <= 1e-3 || !x_px.is_finite() {
            return None;
        }
        let continuous = (x_px - self.center_x) / self.lane_width + SIM_CENTER_LANE;
        let idx = continuous.round() as i32;
        if (0..SIM_LANES as i32).contains(&idx) {
            Some(idx as usize)
        } else {
            None
        }
    }

    /// Field image (`bg_line_rhythm.png`) rect: centered horizontally, apex on the note vanishing
    /// point `(center_x, 0)`, bottom pinned to the judgement line.
    ///
    /// The 7-lane dividers are baked into the texture and converge at its top-edge center, i.e. the
    /// note-path vanishing point. They only stay collinear with the rendered note paths while that
    /// apex sits exactly on `y = 0`, so the height is the judgement-line depth and the image is
    /// stretched vertically instead of following its native `1160 x 610` aspect. Width follows the
    /// 7-lane span, so widening lanes can legitimately push the image past the viewport edges.
    pub fn field_image_rect(&self) -> ScreenRect {
        let w = FIELD_IMAGE_LANE_SPAN * SIM_LANES as f32 * self.lane_width;
        let h = self.lane_height.max(1.0);
        ScreenRect::new(self.center_x - w * 0.5, 0.0, w, h)
    }

    /// Judgement play line (`game_play_line.png`) rect: centered on the judgement line, height from
    /// the texture's real aspect (official skins range 18–186 px tall, so no constant can fit).
    pub fn play_line_rect_for(&self, tex_w: u32, tex_h: u32) -> ScreenRect {
        let w = PLAY_LINE_LANE_SPAN * SIM_LANES as f32 * self.lane_width;
        let h = (w * texture_aspect(tex_w, tex_h, PLAY_LINE_ASPECT_FALLBACK)).max(1.0);
        ScreenRect::new(self.center_x - w * 0.5, self.lane_height - h * 0.5, w, h)
    }

    /// Play line rect using the fallback aspect.
    pub fn play_line_rect(&self) -> ScreenRect {
        self.play_line_rect_for(0, 0)
    }

    /// Full-screen `cover` rect for background image (never leaves black bars on 20:9 or 4:3).
    pub fn background_cover_rect(&self, img_w: u32, img_h: u32) -> ScreenRect {
        let iw = img_w.max(1) as f32;
        let ih = img_h.max(1) as f32;
        let scale = (self.surface_w / iw).max(self.surface_h / ih);
        let w = iw * scale;
        let h = ih * scale;
        ScreenRect::new(
            (self.surface_w - w) * 0.5,
            (self.surface_h - h) * 0.5,
            w,
            h,
        )
    }

    /// Base width of a standard note (tap/flick/skill/long) at approach `a`.
    #[inline]
    pub fn note_width(&self, a: f64) -> f32 {
        SIM_NOTE_W_RATIO * self.note_size * self.lane_width * (a as f32)
    }

    /// Note rectangle preserving the sprite's natural aspect ratio (`h / w`).
    pub fn note_rect(&self, lane: f64, a: f64, sprite_w: f32, sprite_h: f32) -> ScreenRect {
        let w = self.note_width(a);
        let aspect = if sprite_w > 0.0 && sprite_h > 0.0 {
            sprite_h / sprite_w
        } else {
            SIM_SPRITE_ASPECT_FALLBACK
        };
        let h = w * aspect;
        let cx = self.lane_center_x(lane, a);
        let cy = self.field_y(a);
        ScreenRect::new(cx - w * 0.5, cy - h * 0.5, w, h)
    }

    /// Directional flick note width (design width 45 vs standard 36 -> 1.25x standard).
    pub fn directional_note_rect(
        &self,
        lane: f64,
        a: f64,
        sprite_w: f32,
        sprite_h: f32,
        ink_left: f32,
        ink_right: f32,
    ) -> ScreenRect {
        let raw_w = self.note_width(a) * (NOTE_DIR_DESIGN_W / NOTE_MAIN_DESIGN_W);
        let aspect = if sprite_w > 0.0 && sprite_h > 0.0 {
            sprite_h / sprite_w
        } else {
            SIM_SPRITE_ASPECT_FALLBACK
        };
        let h = raw_w * aspect;
        let cx = self.lane_center_x(lane, a);
        let cy = self.field_y(a);
        let ink_center = 0.5 * (ink_left + (1.0 - ink_right));
        let ink_shift = (0.5 - ink_center) * raw_w;
        ScreenRect::new(cx - raw_w * 0.5 + ink_shift, cy - h * 0.5, raw_w, h)
    }

    /// Simultaneous click line thickness at approach `a`.
    #[inline]
    pub fn dual_line_thickness(&self, a: f64) -> f32 {
        (0.08 * self.lane_width * self.note_size * (a as f32)).max(1.5)
    }

    /// 4 corner points `[top_left, top_right, bottom_right, bottom_left]` for a sheared lane flash beam
    /// radiating from the vanishing point `(center_x, 0)` down to `lane_height`.
    pub fn lane_flash_quad(&self, visual_lane: usize) -> [(f32, f32); 4] {
        let l = (visual_lane as f32) - SIM_CENTER_LANE;
        let bottom_l = self.center_x + (l - 0.5) * self.lane_width;
        let bottom_r = self.center_x + (l + 0.5) * self.lane_width;
        let top_a = APPROACH_FLOOR as f32;
        let top_l = self.center_x + (l - 0.5) * self.lane_width * top_a;
        let top_r = self.center_x + (l + 0.5) * self.lane_width * top_a;
        let top_y = self.lane_height * top_a;
        let bot_y = self.lane_height;
        [(top_l, top_y), (top_r, top_y), (bottom_r, bot_y), (bottom_l, bot_y)]
    }
    /// Computes HUD scale tied to the same layout tier as stage lanes (Ticket 15 & 16).
    ///
    /// Keeps top-bar width ratio constant within each tier (`34.0%` on Tablet, `25.6%` on Phone).
    #[inline]
    pub fn hud_scale(&self, usable_w: f32) -> f32 {
        let w = usable_w.max(320.0);
        let tier_scale = match self.tier {
            StageTier::Tablet => 1.0,
            StageTier::Phone => LANE_RATIO_W_PHONE / LANE_RATIO_W_TABLET,
        };
        (w / 1920.0) * tier_scale
    }
}

/// Pre-computed top-bar HUD geometry aligned to 4-slice caps (`score-bar.png` / `life-bar.png`)
/// and safe-area insets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudLayout {
    pub scale: f32,
    pub top_y: f32,
    pub score_box: ScreenRect,
    pub score_band: ScreenRect,
    pub score_ky: f32,
    pub life_box: ScreenRect,
    pub life_fill_max: ScreenRect,
    pub life_fill_radius: f32,
    pub life_ky: f32,
    pub pause_box: ScreenRect,
}

impl HudLayout {
    pub fn compute(metrics: &FieldMetrics, safe_insets: SafeInsetsPx) -> Self {
        let insets = safe_insets.sanitized();
        let actual_usable_w = (metrics.surface_w - insets.left - insets.right).max(1.0);
        let max_non_overlap_s = actual_usable_w / (28.0 + 652.0 + 16.0 + 350.0 + 16.0 + 78.0 + 28.0 + 8.0);
        let s = metrics.hud_scale(actual_usable_w.max(320.0)).min(max_non_overlap_s);
        let top_y = insets.top + 22.0 * s;

        let score_box = ScreenRect::new(insets.left + 28.0 * s, top_y, 652.0 * s, 105.0 * s);
        let score_ky = score_box.h / 132.0;
        // `score-bar.png` 4-slice: left cap 60px fixed, flex middle (190+310=500px), right cap 33px fixed.
        // Dark trough starts at src x=64 (4px inside flex[1]) and ends at src x=585 (8px from right edge).
        let score_flex_src = 500.0f32;
        let score_flex_dst = (score_box.w - (60.0 + 33.0) * score_ky).max(0.0);
        let score_flex_px = score_flex_dst / score_flex_src;
        let band_x = score_box.x + 60.0 * score_ky + 4.0 * score_flex_px;
        let band_right = score_box.right() - 8.0 * score_ky;
        let score_band = ScreenRect::new(
            band_x,
            score_box.y + 10.0 * score_ky,
            (band_right - band_x).max(1.0),
            41.0 * score_ky,
        );

        let pause_sz = 78.0 * s;
        let pause_x = metrics.surface_w - insets.right - 28.0 * s - pause_sz;
        let pause_box = ScreenRect::new(pause_x, top_y, pause_sz, pause_sz);

        let life_w = 350.0 * s;
        let life_h = 82.0 * s;
        let life_x = pause_x - 16.0 * s - life_w;
        let life_box = ScreenRect::new(life_x, top_y, life_w, life_h);
        let life_ky = life_h / 115.0;
        let life_inset = 4.0 * life_ky;
        let trough_h = 50.0 * life_ky;
        // `life-bar.png` 4-slice: left cap 78px fixed (trough left edge), right cap 52px (11px right margin).
        let life_fill_max = ScreenRect::new(
            life_x + 78.0 * life_ky + life_inset,
            top_y + 9.0 * life_ky + life_inset,
            (life_w - (540.0 - 451.0) * life_ky - 2.0 * life_inset).max(1.0),
            (trough_h - 2.0 * life_inset).max(1.0),
        );
        let life_fill_radius = (0.15 * trough_h - life_inset).max(0.0);

        Self {
            scale: s,
            top_y,
            score_box,
            score_band,
            score_ky,
            life_box,
            life_fill_max,
            life_fill_radius,
            life_ky,
            pause_box,
        }
    }
}


/// Piecewise BanG Dream (`sonolus-bandori-engine`) note approach duration `T` in seconds:
/// - `n <= 11`: `(12 - n) / 2` (1..11 -> 5.5s..0.5s)
/// - `n > 11`:  `(16 - n) / 10` (11..12 -> 0.5s..0.4s)
///
/// Clamped at `APPROACH_MIN_SECONDS` (`0.1s`) to guard extreme speeds.
#[inline]
pub fn approach_seconds(note_speed: f32) -> f64 {
    let n = if note_speed.is_finite() {
        f64::from(note_speed.clamp(1.0, 15.9))
    } else {
        9.5
    };
    let t = if n <= 11.0 {
        (12.0 - n) * 0.5
    } else {
        (16.0 - n) * 0.1
    };
    t.max(APPROACH_MIN_SECONDS)
}

/// Evaluates BanG Dream pseudo-perspective approach factor `A`:
/// `A = 0.05 + 0.95 * 1.1^(50 * delta_visual / T)`, where `delta_visual = now_visual - note_visual`.
#[inline]
pub fn approach_a(delta_visual: f64, duration_sec: f64) -> f64 {
    let t = duration_sec.max(APPROACH_MIN_SECONDS);
    let exponent = (APPROACH_EXP * delta_visual / t).clamp(-1000.0, 20.0);
    APPROACH_FLOOR + APPROACH_RANGE * APPROACH_BASE.powf(exponent)
}

/// Returns `true` if a note at `note_visual` is inside the visible approach window for `now_visual`.
#[inline]
pub fn is_visual_in_window(note_visual: f64, now_visual: f64, duration_sec: f64, past_grace: f64) -> bool {
    let delta = now_visual - note_visual;
    delta >= -duration_sec && delta <= past_grace
}

/// Combo pop scale curve matching Bestdori / AAO Editor (`0.8 -> 1.1 at 0.1s -> 1.0 at 0.2s`).
#[inline]
pub fn combo_pop_scale(seconds_since_hit: f64) -> f32 {
    let we = -seconds_since_hit.max(0.0);
    let s = if we < -0.2 {
        1.0
    } else if we < -0.1 {
        we + 1.2
    } else {
        1.1 - 3.0 * (we + 0.1)
    };
    s.clamp(0.75, 1.15) as f32
}

#[inline]
pub fn ease_in_cubic(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * c
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}
