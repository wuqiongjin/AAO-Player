//! Pure CPU O(1)-draw-call scene batcher for AAO Player's 120Hz `wgpu` renderer.

use std::fmt::Write;

use aao_chart::{CompiledNoteKind, CompiledPlayChart, Direction, SlideNodeRole};
use aao_judge::{ActiveTouchTracker, JudgeEngine, JudgeGrade, MAX_SNAPSHOT_ACTIVE_HOLDS, TimingBias};
use bytemuck::{Pod, Zeroable};

use crate::assets::{JudgeKind, PackRect, VisualPackBundle};
use crate::config::{RenderConfig, SafeInsetsPx};
use crate::font::{LIFE_GAUGE_UV, RADIAL_CIRCLE_UV, RANK_TICK_UV, SOFT_BEAM_UV, UvRect, WHITE_UV, glyph_uv, rank_letter_uv};
use crate::geometry::{
    FieldMetrics, HudLayout, SIM_HOLD_RING_SQUASH, SIM_LANE_FLASH_ALPHA, SIM_LANE_FLASH_DURATION,
    SIM_SPRITE_EFFECT_DURATION, ScreenRect, StageTier, approach_a, approach_seconds,
    combo_pop_scale, ease_in_cubic, ease_out_cubic, is_visual_in_window,
};

/// Duration (seconds) of the judgement-line slot glow emitted on an empty-lane tap (Ticket 19).
const EMPTY_TAP_SLOT_DURATION: f64 = 0.4;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct SpriteVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub mode: u32,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureSlot {
    Procedural = 0,
    Background = 1,
    Field = 2,
    PlayLine = 3,
    Simultaneous = 4,
    NoteAtlas = 5,
    DirectionalAtlas = 6,
    Particles = 7,
    JudgeAtlas = 8,
    Digits = 9,
    Combo = 10,
    ScoreBar = 11,
    ScoreFill = 12,
    StarFlow = 13,
    LifeBar = 14,
    Pause = 15,
    AutoLive = 16,
}

impl TextureSlot {
    pub const COUNT: usize = 17;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendKind {
    Alpha,
    Additive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteBatch {
    pub slot: TextureSlot,
    pub blend: BlendKind,
    pub vertex_start: u32,
    pub vertex_count: u32,
}

#[derive(Debug, Default)]
pub struct SpriteBatchList {
    pub vertices: Vec<SpriteVertex>,
    pub batches: Vec<SpriteBatch>,
}

impl SpriteBatchList {
    pub fn with_capacity() -> Self {
        Self {
            vertices: Vec::with_capacity(8192),
            batches: Vec::with_capacity(32),
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.batches.clear();
    }

    #[inline]
    fn append_batch_vertices(&mut self, slot: TextureSlot, blend: BlendKind, count: u32) {
        let start = self.vertices.len() as u32 - count;
        if let Some(last) = self.batches.last_mut()
            && last.slot == slot
            && last.blend == blend
            && last.vertex_start + last.vertex_count == start
        {
            last.vertex_count += count;
        } else {
            self.batches.push(SpriteBatch {
                slot,
                blend,
                vertex_start: start,
                vertex_count: count,
            });
        }
    }

    #[inline]
    pub fn push_quad(
        &mut self,
        slot: TextureSlot,
        blend: BlendKind,
        rect: ScreenRect,
        uv: UvRect,
        color: [f32; 4],
        mode: u32,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color[3] <= 0.001 {
            return;
        }
        let x0 = rect.x;
        let y0 = rect.y;
        let x1 = rect.x + rect.w;
        let y1 = rect.y + rect.h;
        self.push_quad_pts(
            slot,
            blend,
            [(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            [(uv.u0, uv.v0), (uv.u1, uv.v0), (uv.u1, uv.v1), (uv.u0, uv.v1)],
            color,
            mode,
        );
    }

    #[inline]
    pub fn push_quad_pts(
        &mut self,
        slot: TextureSlot,
        blend: BlendKind,
        pts: [(f32, f32); 4],
        uvs: [(f32, f32); 4],
        color: [f32; 4],
        mode: u32,
    ) {
        let v0 = SpriteVertex { pos: [pts[0].0, pts[0].1], uv: [uvs[0].0, uvs[0].1], color, mode };
        let v1 = SpriteVertex { pos: [pts[1].0, pts[1].1], uv: [uvs[1].0, uvs[1].1], color, mode };
        let v2 = SpriteVertex { pos: [pts[2].0, pts[2].1], uv: [uvs[2].0, uvs[2].1], color, mode };
        let v3 = SpriteVertex { pos: [pts[3].0, pts[3].1], uv: [uvs[3].0, uvs[3].1], color, mode };
        self.vertices.extend_from_slice(&[v0, v1, v3, v1, v2, v3]);
        self.append_batch_vertices(slot, blend, 6);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_rotated_quad(
        &mut self,
        slot: TextureSlot,
        blend: BlendKind,
        cx: f32,
        cy: f32,
        half_w: f32,
        half_h: f32,
        angle_rad: f32,
        squash_y: f32,
        uv: UvRect,
        color: [f32; 4],
        mode: u32,
    ) {
        let (sin_a, cos_a) = angle_rad.sin_cos();
        let corners = [(-half_w, -half_h), (half_w, -half_h), (half_w, half_h), (-half_w, half_h)];
        let mut pts = [(0.0f32, 0.0f32); 4];
        for (i, (lx, ly)) in corners.into_iter().enumerate() {
            pts[i] = (cx + lx * cos_a - ly * sin_a, cy + (lx * sin_a + ly * cos_a) * squash_y);
        }
        self.push_quad_pts(
            slot,
            blend,
            pts,
            [(uv.u0, uv.v0), (uv.u1, uv.v0), (uv.u1, uv.v1), (uv.u0, uv.v1)],
            color,
            mode,
        );
    }

    /// Emits a quad whose bottom-center pivot `(px, py)` is rotated by `angle_rad`
    /// (matching Canvas2D `translate(px, py); rotate(angle); drawImage(..., -w/2, -h, w, h)`).
    #[allow(clippy::too_many_arguments)]
    pub fn push_bottom_rotated_quad(
        &mut self,
        slot: TextureSlot,
        blend: BlendKind,
        px: f32,
        py: f32,
        w: f32,
        h: f32,
        angle_rad: f32,
        uv: UvRect,
        color: [f32; 4],
        mode: u32,
    ) {
        if w <= 0.0 || h <= 0.0 || color[3] <= 0.001 {
            return;
        }
        let (sin_a, cos_a) = angle_rad.sin_cos();
        let hw = w * 0.5;
        let corners = [(-hw, -h), (hw, -h), (hw, 0.0), (-hw, 0.0)];
        let mut pts = [(0.0f32, 0.0f32); 4];
        for (i, (lx, ly)) in corners.into_iter().enumerate() {
            pts[i] = (px + lx * cos_a - ly * sin_a, py + lx * sin_a + ly * cos_a);
        }
        self.push_quad_pts(
            slot,
            blend,
            pts,
            [(uv.u0, uv.v0), (uv.u1, uv.v0), (uv.u1, uv.v1), (uv.u0, uv.v1)],
            color,
            mode,
        );
    }

    /// Emits a rounded rectangle clipped horizontally to `clip_right_x` with interpolated UVs.
    #[allow(clippy::too_many_arguments)]
    pub fn push_rounded_rect(
        &mut self,
        slot: TextureSlot,
        blend: BlendKind,
        rect: ScreenRect,
        clip_right_x: f32,
        radius: f32,
        uv: UvRect,
        color: [f32; 4],
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 || clip_right_x <= rect.x {
            return;
        }
        let max_x = clip_right_x.min(rect.right());
        let r = radius.clamp(0.0, (rect.w * 0.5).min(rect.h * 0.5));
        if r <= 0.5 {
            let t_max = ((max_x - rect.x) / rect.w).clamp(0.0, 1.0);
            let u1 = uv.u0 + (uv.u1 - uv.u0) * t_max;
            let v0 = SpriteVertex { pos: [rect.x, rect.y], uv: [uv.u0, uv.v0], color, mode: 0 };
            let v1 = SpriteVertex { pos: [max_x, rect.y], uv: [u1, uv.v0], color, mode: 0 };
            let v2 = SpriteVertex { pos: [max_x, rect.bottom()], uv: [u1, uv.v1], color, mode: 0 };
            let v3 = SpriteVertex { pos: [rect.x, rect.bottom()], uv: [uv.u0, uv.v1], color, mode: 0 };
            self.vertices.extend_from_slice(&[v0, v1, v3, v1, v2, v3]);
            self.append_batch_vertices(slot, blend, 6);
            return;
        }

        let x0 = rect.x;
        let y0 = rect.y;
        let x1 = rect.right();
        let y1 = rect.bottom();
        let mut vert_count = 0u32;

        let make_v = |px: f32, py: f32| -> SpriteVertex {
            let cx = px.clamp(x0, max_x);
            let tx = ((cx - x0) / rect.w).clamp(0.0, 1.0);
            let ty = ((py - y0) / rect.h).clamp(0.0, 1.0);
            SpriteVertex {
                pos: [cx, py],
                uv: [uv.u0 + (uv.u1 - uv.u0) * tx, uv.v0 + (uv.v1 - uv.v0) * ty],
                color,
                mode: 0,
            }
        };

        let mut push_tri = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
            let ca = (a.0.clamp(x0, max_x), a.1);
            let cb = (b.0.clamp(x0, max_x), b.1);
            let cc = (c.0.clamp(x0, max_x), c.1);
            let area2 = (cb.0 - ca.0) * (cc.1 - ca.1) - (cb.1 - ca.1) * (cc.0 - ca.0);
            if area2.abs() <= 1e-4 {
                return;
            }
            self.vertices.push(make_v(ca.0, ca.1));
            self.vertices.push(make_v(cb.0, cb.1));
            self.vertices.push(make_v(cc.0, cc.1));
            vert_count += 3;
        };

        let mut push_box = |bx0: f32, by0: f32, bx1: f32, by1: f32| {
            let cx0 = bx0.clamp(x0, max_x);
            let cx1 = bx1.clamp(x0, max_x);
            if cx1 - cx0 <= 1e-3 || by1 - by0 <= 1e-3 {
                return;
            }
            push_tri((cx0, by0), (cx1, by0), (cx0, by1));
            push_tri((cx1, by0), (cx1, by1), (cx0, by1));
        };

        let ix0 = x0 + r;
        let ix1 = x1 - r;
        let iy0 = y0 + r;
        let iy1 = y1 - r;

        push_box(ix0, y0, ix1, y1);
        push_box(x0, iy0, ix0, iy1);
        push_box(ix1, iy0, x1, iy1);

        const SEGMENTS: usize = 5;
        let corners = [
            (ix0, iy0, std::f32::consts::PI, std::f32::consts::PI * 1.5),
            (ix1, iy0, std::f32::consts::PI * 1.5, std::f32::consts::TAU),
            (ix1, iy1, 0.0, std::f32::consts::FRAC_PI_2),
            (ix0, iy1, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        ];
        for (cx, cy, a0, a1) in corners {
            for s in 0..SEGMENTS {
                let t0 = a0 + (a1 - a0) * (s as f32 / SEGMENTS as f32);
                let t1 = a0 + (a1 - a0) * ((s + 1) as f32 / SEGMENTS as f32);
                let p0 = (cx + r * t0.cos(), cy + r * t0.sin());
                let p1 = (cx + r * t1.cos(), cy + r * t1.sin());
                push_tri((cx, cy), p0, p1);
            }
        }

        if vert_count > 0 {
            self.append_batch_vertices(slot, blend, vert_count);
        }
    }

    pub fn push_bitmap_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        char_h: f32,
        color: [f32; 4],
        align_right: bool,
    ) {
        self.push_bitmap_text_aligned(text, x, y, char_h, color, if align_right { 1.0 } else { 0.0 });
    }

    /// Draws `text` with horizontal alignment `align` (`0.0` = left, `0.5` = center, `1.0` = right).
    pub fn push_bitmap_text_aligned(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        char_h: f32,
        color: [f32; 4],
        align: f32,
    ) {
        let char_w = char_h * (5.0 / 7.0);
        let step = char_w * 1.25;
        let total_w = if text.is_empty() {
            0.0
        } else {
            (text.len() as f32) * step - (step - char_w)
        };
        let mut cur_x = x - total_w * align;
        for b in text.bytes() {
            if b != b' ' {
                self.push_quad(
                    TextureSlot::Procedural,
                    BlendKind::Alpha,
                    ScreenRect::new(cur_x, y, char_w, char_h),
                    glyph_uv(b),
                    color,
                    0,
                );
            }
            cur_x += step;
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TextureDimensions {
    pub dims: [(u32, u32); TextureSlot::COUNT],
    pub loaded: [bool; TextureSlot::COUNT],
}

impl Default for TextureDimensions {
    fn default() -> Self {
        Self { dims: [(1, 1); TextureSlot::COUNT], loaded: [false; TextureSlot::COUNT] }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTelemetry {
    pub fps: f32,
    pub now_sec: f64,
    pub is_playing: bool,
    /// Real `CADisplayLink` period in ms (8.3 at 120 Hz, 16.7 at 60 Hz); `0.0` before the first tick.
    pub display_link_ms: f32,
    /// Time blocked inside `get_current_texture()` acquiring a swapchain drawable.
    pub acquire_ms: f32,
    /// CPU-side time spent building the scene and submitting GPU commands.
    pub cpu_ms: f32,
    /// Time blocked waiting for the next vsync notification.
    pub wait_ms: f32,
}

#[derive(Debug, Clone, Copy)]
enum EffectRecipe {
    Tap,
    Flick,
    Skill,
    Directional { dir_sign: f32 },
}

#[derive(Debug, Clone, Copy)]
struct ActiveHitEffect {
    cx: f32,
    cy: f32,
    age: f32,
    tint: [f32; 3],
    recipe: EffectRecipe,
}

pub struct SceneFrame {
    pub pre_band: SpriteBatchList,
    pub post_band: SpriteBatchList,
    visible_notes: Vec<(usize, f64)>,
    active_effects: Vec<ActiveHitEffect>,
    active_holds: Vec<(f64, bool)>,
    text_buf: String,
}

impl Default for SceneFrame {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneFrame {
    pub fn new() -> Self {
        Self {
            pre_band: SpriteBatchList::with_capacity(),
            post_band: SpriteBatchList::with_capacity(),
            visible_notes: Vec::with_capacity(256),
            active_effects: Vec::with_capacity(48),
            active_holds: Vec::with_capacity(MAX_SNAPSHOT_ACTIVE_HOLDS),
            text_buf: String::with_capacity(96),
        }
    }

    pub fn draw_call_count(&self, has_bands: bool) -> usize {
        self.pre_band.batches.len() + usize::from(has_bands) + self.post_band.batches.len()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        chart: Option<&CompiledPlayChart>,
        packs: &VisualPackBundle,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        config: RenderConfig,
        safe_insets: SafeInsetsPx,
        touches: &ActiveTouchTracker,
        telemetry: FrameTelemetry,
    ) {
        self.build_with_judge(
            chart,
            packs,
            tex_dims,
            metrics,
            config,
            safe_insets,
            touches,
            telemetry,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_with_judge(
        &mut self,
        chart: Option<&CompiledPlayChart>,
        packs: &VisualPackBundle,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        config: RenderConfig,
        safe_insets: SafeInsetsPx,
        touches: &ActiveTouchTracker,
        telemetry: FrameTelemetry,
        judge: Option<&JudgeEngine>,
    ) {
        self.pre_band.clear();
        self.post_band.clear();
        self.visible_notes.clear();
        self.active_effects.clear();
        self.active_holds.clear();
        let active_judge = if config.auto_play { None } else { judge };

        let now_sec = telemetry.now_sec;
        let duration = approach_seconds(config.note_speed);
        let now_visual = chart.map_or(now_sec, |c| c.time_scale_timeline.visual_distance_at(now_sec));

        let b = config.bg_brightness;
        if tex_dims.loaded[TextureSlot::Background as usize] {
            let (bw, bh) = tex_dims.dims[TextureSlot::Background as usize];
            self.pre_band.push_quad(
                TextureSlot::Background,
                BlendKind::Alpha,
                metrics.background_cover_rect(bw, bh),
                FULL_UV,
                [b, b, b, 1.0],
                0,
            );
        } else {
            self.pre_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(0.0, 0.0, metrics.surface_w, metrics.surface_h),
                WHITE_UV,
                [0.05 * b, 0.07 * b, 0.11 * b, 1.0],
                0,
            );
        }

        if tex_dims.loaded[TextureSlot::Field as usize] {
            self.pre_band.push_quad(
                TextureSlot::Field,
                BlendKind::Alpha,
                metrics.field_image_rect(),
                FULL_UV,
                [1.0, 1.0, 1.0, 1.0],
                0,
            );
        } else {
            self.pre_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                metrics.field_image_rect(),
                WHITE_UV,
                [0.08, 0.11, 0.18, 0.78],
                0,
            );
        }

        let mut lane_flash_alpha = [0.0f32; 7];
        if config.auto_play && let Some(chart) = chart {
            let mut idx = chart.notes.partition_point(|n| n.real_seconds <= now_sec);
            while idx > 0 {
                idx -= 1;
                let note = &chart.notes[idx];
                let age = now_sec - note.real_seconds;
                if age > SIM_LANE_FLASH_DURATION {
                    break;
                }
                let eff_lane = metrics.effective_lane(note.lane).round() as i32;
                if (0..7).contains(&eff_lane) {
                    let a = SIM_LANE_FLASH_ALPHA * (1.0 - (age / SIM_LANE_FLASH_DURATION) as f32);
                    let slot = &mut lane_flash_alpha[eff_lane as usize];
                    if a > *slot {
                        *slot = a;
                    }
                }
            }
        } else if let Some(j) = active_judge {
            for ev in j.snapshot().hit_effects() {
                let age = now_sec - ev.hit_time;
                if (0.0..=SIM_LANE_FLASH_DURATION).contains(&age) {
                    let eff_lane = metrics.effective_lane(ev.lane).round() as i32;
                    if (0..7).contains(&eff_lane) {
                        let a = SIM_LANE_FLASH_ALPHA * (1.0 - (age / SIM_LANE_FLASH_DURATION) as f32);
                        let slot = &mut lane_flash_alpha[eff_lane as usize];
                        if a > *slot {
                            *slot = a;
                        }
                    }
                }
            }
            for ev in j.snapshot().empty_taps() {
                let raw_age = now_sec - ev.tap_time;
                if (-0.02..=SIM_LANE_FLASH_DURATION).contains(&raw_age) {
                    let lane = ev.visual_lane as usize;
                    if lane < 7 {
                        let age = raw_age.max(0.0);
                        let a = SIM_LANE_FLASH_ALPHA * (1.0 - (age / SIM_LANE_FLASH_DURATION) as f32);
                        let slot = &mut lane_flash_alpha[lane];
                        if a > *slot {
                            *slot = a;
                        }
                    }
                }
            }
        }

        let beam_uvs = [
            (SOFT_BEAM_UV.u0, SOFT_BEAM_UV.v0),
            (SOFT_BEAM_UV.u0, SOFT_BEAM_UV.v1),
            (SOFT_BEAM_UV.u1, SOFT_BEAM_UV.v1),
            (SOFT_BEAM_UV.u1, SOFT_BEAM_UV.v0),
        ];
        for (lane, &flash) in lane_flash_alpha.iter().enumerate() {
            if flash > 0.01 {
                self.pre_band.push_quad_pts(
                    TextureSlot::Procedural,
                    BlendKind::Additive,
                    metrics.lane_flash_quad(lane),
                    beam_uvs,
                    [0.85, 0.94, 1.0, flash],
                    0,
                );
            }
        }

        if tex_dims.loaded[TextureSlot::PlayLine as usize] {
            let (pw, ph) = tex_dims.dims[TextureSlot::PlayLine as usize];
            self.pre_band.push_quad(
                TextureSlot::PlayLine,
                BlendKind::Alpha,
                metrics.play_line_rect_for(pw, ph),
                FULL_UV,
                [1.0, 1.0, 1.0, 1.0],
                0,
            );
        } else {
            let prect = metrics.play_line_rect();
            self.pre_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(prect.x, metrics.lane_height - 3.0, prect.w, 6.0),
                WHITE_UV,
                [0.95, 0.32, 0.58, 0.95],
                0,
            );
        }

        if let Some(chart) = chart {
            if config.simultaneous_click_lines {
                self.emit_simultaneous_lines(
                    chart,
                    tex_dims,
                    metrics,
                    now_sec,
                    now_visual,
                    duration,
                    if active_judge.is_some() { config.start_seconds } else { 0.0 },
                    active_judge,
                );
            }
            self.emit_notes(chart, packs, tex_dims, metrics, config, now_sec, now_visual, duration, active_judge);
            if config.auto_play || active_judge.is_some() {
                self.emit_effects_and_holds(chart, packs, tex_dims, metrics, config, now_sec, active_judge);
            }
        }

        self.emit_hud(chart, packs, tex_dims, metrics, config, safe_insets, touches, telemetry, active_judge);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_simultaneous_lines(
        &mut self,
        chart: &CompiledPlayChart,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        now_sec: f64,
        now_visual: f64,
        duration: f64,
        start_seconds: f64,
        judge: Option<&JudgeEngine>,
    ) {
        let slot = if tex_dims.loaded[TextureSlot::Simultaneous as usize] {
            TextureSlot::Simultaneous
        } else {
            TextureSlot::Procedural
        };
        let uv = if slot == TextureSlot::Simultaneous { FULL_UV } else { WHITE_UV };
        let color = if slot == TextureSlot::Simultaneous {
            [1.0, 1.0, 1.0, 0.95]
        } else {
            [0.95, 0.98, 1.0, 0.85]
        };

        for line in &chart.simultaneous_lines {
            if line.real_seconds < now_sec
                || line.real_seconds < start_seconds - 1e-6
                || !is_visual_in_window(line.visual_distance, now_visual, duration, 0.0)
            {
                continue;
            }
            let start = line.lanes_start as usize;
            let end = start + line.lanes_len as usize;
            let Some(lanes) = chart.simultaneous_lanes_pool.get(start..end) else {
                continue;
            };
            let note_indices = chart.simultaneous_note_indices(line);
            if lanes.len() < 2 {
                continue;
            }
            let a = approach_a(now_visual - line.visual_distance, duration);
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut visible_count = 0usize;
            for (i, &lane) in lanes.iter().enumerate() {
                if let Some(j) = judge
                    && let Some(&nidx) = note_indices.get(i)
                    && !j.is_note_visible(nidx as usize)
                {
                    continue;
                }
                let x = metrics.lane_center_x(lane, a);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                visible_count += 1;
            }
            if visible_count < 2 {
                continue;
            }
            let h = metrics.dual_line_thickness(a);
            self.post_band.push_quad(
                slot,
                BlendKind::Alpha,
                ScreenRect::new(min_x, metrics.field_y(a) - h * 0.5, max_x - min_x, h),
                uv,
                color,
                0,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_notes(
        &mut self,
        chart: &CompiledPlayChart,
        packs: &VisualPackBundle,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        config: RenderConfig,
        now_sec: f64,
        now_visual: f64,
        duration: f64,
        judge: Option<&JudgeEngine>,
    ) {
        let past_grace = if config.auto_play {
            0.0
        } else if let Some(j) = judge {
            (j.config().preset.windows().slide_late_ms * 0.001).max(0.15)
        } else {
            0.14
        };
        for (idx, note) in chart.notes.iter().enumerate() {
            if config.auto_play && note.real_seconds < now_sec {
                continue;
            }
            if let Some(j) = judge
                && !j.is_note_visible(idx)
            {
                continue;
            }
            if !is_visual_in_window(note.visual_distance, now_visual, duration, past_grace) {
                continue;
            }
            self.visible_notes.push((idx, approach_a(now_visual - note.visual_distance, duration)));
        }

        self.visible_notes
            .sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

        let note_loaded = tex_dims.loaded[TextureSlot::NoteAtlas as usize];
        let dir_loaded = tex_dims.loaded[TextureSlot::DirectionalAtlas as usize];
        let note_aw = packs.note_skin.atlas_width.max(tex_dims.dims[TextureSlot::NoteAtlas as usize].0).max(1);
        let note_ah = packs.note_skin.atlas_height.max(tex_dims.dims[TextureSlot::NoteAtlas as usize].1).max(1);
        let dir_aw = packs.directional_flick.atlas_width.max(tex_dims.dims[TextureSlot::DirectionalAtlas as usize].0).max(1);
        let dir_ah = packs.directional_flick.atlas_height.max(tex_dims.dims[TextureSlot::DirectionalAtlas as usize].1).max(1);

        let visible_len = self.visible_notes.len();
        for vi in 0..visible_len {
            let (idx, a) = self.visible_notes[vi];
            let note = &chart.notes[idx];
            let lane_idx = (metrics.effective_lane(note.lane).round() as isize).clamp(0, 6) as usize;

            match note.kind {
                CompiledNoteKind::Single { flick, skill } => {
                    let sprite = if flick {
                        packs.note_skin.sprites.flick.get(lane_idx).copied().flatten()
                    } else if skill {
                        packs.note_skin.sprites.skill.get(lane_idx).copied().flatten()
                    } else {
                        packs.note_skin.sprites.tap.get(lane_idx).copied().flatten()
                    };
                    let fallback = if flick {
                        [1.0, 0.34, 0.66, 1.0]
                    } else if skill {
                        [1.0, 0.84, 0.22, 1.0]
                    } else {
                        [0.32, 0.82, 1.0, 1.0]
                    };
                    let rect = metrics.note_rect(
                        note.lane,
                        a,
                        sprite.map_or(308.0, |r| r.w),
                        sprite.map_or(120.0, |r| r.h),
                    );
                    self.emit_note_sprite(note_loaded, TextureSlot::NoteAtlas, note_aw, note_ah, sprite, rect, fallback);
                    if flick && let Some(top) = packs.note_skin.sprites.flick_top {
                        let base_rect = metrics.note_rect(note.lane, a, 308.0, 120.0);
                        let tw = base_rect.w * (top.w / 308.0);
                        let th = tw * (top.h / top.w.max(1.0));
                        let cx = metrics.lane_center_x(note.lane, a);
                        let cy = metrics.field_y(a) - th * 0.55;
                        self.emit_note_sprite(
                            note_loaded,
                            TextureSlot::NoteAtlas,
                            note_aw,
                            note_ah,
                            Some(top),
                            ScreenRect::new(cx - tw * 0.5, cy - th * 0.5, tw, th),
                            [1.0, 0.38, 0.72, 1.0],
                        );
                    }
                }
                CompiledNoteKind::SlideNode { role, flick, skill, .. } => {
                    let sprite = match role {
                        SlideNodeRole::Tick => packs.note_skin.sprites.slide_among,
                        SlideNodeRole::Start | SlideNodeRole::End | SlideNodeRole::SingleEndpoint => {
                            if flick {
                                packs.note_skin.sprites.flick.get(lane_idx).copied().flatten()
                            } else if skill {
                                packs.note_skin.sprites.skill.get(lane_idx).copied().flatten()
                            } else {
                                packs.note_skin.sprites.long.get(lane_idx).copied().flatten()
                            }
                        }
                    };
                    let fallback = if flick { [1.0, 0.34, 0.66, 1.0] } else { [0.30, 0.94, 0.56, 1.0] };
                    let rect = metrics.note_rect(
                        note.lane,
                        a,
                        sprite.map_or(308.0, |r| r.w),
                        sprite.map_or(120.0, |r| r.h),
                    );
                    self.emit_note_sprite(note_loaded, TextureSlot::NoteAtlas, note_aw, note_ah, sprite, rect, fallback);
                    if flick
                        && matches!(role, SlideNodeRole::End | SlideNodeRole::SingleEndpoint)
                        && let Some(top) = packs.note_skin.sprites.flick_top
                    {
                        let base_rect = metrics.note_rect(note.lane, a, 308.0, 120.0);
                        let tw = base_rect.w * (top.w / 308.0);
                        let th = tw * (top.h / top.w.max(1.0));
                        let cx = metrics.lane_center_x(note.lane, a);
                        let cy = metrics.field_y(a) - th * 0.55;
                        self.emit_note_sprite(
                            note_loaded,
                            TextureSlot::NoteAtlas,
                            note_aw,
                            note_ah,
                            Some(top),
                            ScreenRect::new(cx - tw * 0.5, cy - th * 0.5, tw, th),
                            [1.0, 0.38, 0.72, 1.0],
                        );
                    }
                }
                CompiledNoteKind::Directional { direction, width } => {
                    let is_right = match direction {
                        Direction::Right => !config.mirror,
                        Direction::Left => config.mirror,
                    };
                    let count = (width.round() as i32).clamp(1, 3);
                    let step = if direction == Direction::Right { 1.0 } else { -1.0 };
                    let fallback = if is_right { [1.0, 0.62, 0.20, 1.0] } else { [0.74, 0.42, 1.0, 1.0] };
                    for k in 0..count {
                        let cell_lane = note.lane + (k as f64) * step;
                        let cell_idx = (metrics.effective_lane(cell_lane).round() as isize).clamp(0, 6) as usize;
                        let sprite = if is_right {
                            packs.directional_flick.sprites.dir_r.get(cell_idx).copied().flatten()
                        } else {
                            packs.directional_flick.sprites.dir_l.get(cell_idx).copied().flatten()
                        };
                        let ink = packs.directional_flick.ink_for(is_right, cell_idx);
                        let rect = metrics.directional_note_rect(
                            cell_lane,
                            a,
                            sprite.map_or(308.0, |r| r.w),
                            sprite.map_or(120.0, |r| r.h),
                            ink.ink_left,
                            ink.ink_right,
                        );
                        self.emit_note_sprite(dir_loaded, TextureSlot::DirectionalAtlas, dir_aw, dir_ah, sprite, rect, fallback);
                    }
                    let tip_lane = note.lane + ((count - 1) as f64) * step;
                    let tip_sprite = if is_right {
                        packs.directional_flick.sprites.flick_top_r
                    } else {
                        packs.directional_flick.sprites.flick_top_l
                    };
                    if let Some(tip) = tip_sprite {
                        let base_w = metrics.note_width(a);
                        let tw = base_w * 0.42;
                        let th = tw * (tip.h / tip.w.max(1.0));
                        let side_sign = if is_right { 1.0f32 } else { -1.0f32 };
                        let cx = metrics.lane_center_x(tip_lane, a) + side_sign * base_w * 0.56;
                        let cy = metrics.field_y(a);
                        self.emit_note_sprite(
                            dir_loaded,
                            TextureSlot::DirectionalAtlas,
                            dir_aw,
                            dir_ah,
                            Some(tip),
                            ScreenRect::new(cx - tw * 0.5, cy - th * 0.5, tw, th),
                            fallback,
                        );
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_note_sprite(
        &mut self,
        atlas_loaded: bool,
        slot: TextureSlot,
        atlas_w: u32,
        atlas_h: u32,
        rect: Option<PackRect>,
        screen_rect: ScreenRect,
        fallback_color: [f32; 4],
    ) {
        if atlas_loaded && let Some(pr) = rect {
            let (u0, v0, u1, v1) = pr.uv_bounds(atlas_w, atlas_h);
            self.post_band.push_quad(slot, BlendKind::Alpha, screen_rect, UvRect { u0, v0, u1, v1 }, [1.0; 4], 0);
        } else {
            self.post_band.push_quad(TextureSlot::Procedural, BlendKind::Alpha, screen_rect, WHITE_UV, fallback_color, 0);
        }
    }

    /// Emits AAO-Editor-aligned hit effects (`SIM_SPRITE_EFFECT`, 0.6s) and hold effects
    /// (flat hold cap + `connectionRing` + dual counter-rotating `rotatingRing`s) in 3 O(1) batches.
    #[allow(clippy::too_many_arguments)]
    fn emit_effects_and_holds(
        &mut self,
        chart: &CompiledPlayChart,
        packs: &VisualPackBundle,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        config: RenderConfig,
        now_sec: f64,
        judge: Option<&JudgeEngine>,
    ) {
        let su = metrics.lane_width * metrics.note_size;
        let has_particles = tex_dims.loaded[TextureSlot::Particles as usize];
        let note_loaded = tex_dims.loaded[TextureSlot::NoteAtlas as usize];
        let note_aw = packs.note_skin.atlas_width.max(tex_dims.dims[TextureSlot::NoteAtlas as usize].0).max(1);
        let note_ah = packs.note_skin.atlas_height.max(tex_dims.dims[TextureSlot::NoteAtlas as usize].1).max(1);

        // Pass 1: Active hold cap notes beneath the hold rings (Ticket 16 #8 / AAO-Editor `drawHoldEffects`).
        let flat_long = packs
            .note_skin
            .sprites
            .long
            .get(3)
            .copied()
            .flatten()
            .or_else(|| packs.note_skin.sprites.long.iter().flatten().copied().next());
        if let Some(j) = judge {
            for hold in j.snapshot().active_holds() {
                self.active_holds.push((hold.lane, hold.hold_among));
            }
        } else {
            for band in &chart.bands {
                if band.t0 == band.t1 {
                    continue;
                }
                let t_lo = band.t0.min(band.t1);
                let t_hi = band.t0.max(band.t1);
                if now_sec > t_lo && now_sec <= t_hi {
                    self.active_holds.push((band.lane_at_time(now_sec), band.hold_among));
                }
            }
        }

        let holds_len = self.active_holds.len();
        for hi in 0..holds_len {
            let (lane, hold_among) = self.active_holds[hi];
            let sprite = if hold_among {
                packs.note_skin.sprites.slide_among.or(flat_long)
            } else {
                flat_long
            };
            let rect = metrics.note_rect(
                lane,
                1.0,
                sprite.map_or(308.0, |r| r.w),
                sprite.map_or(120.0, |r| r.h),
            );
            self.emit_note_sprite(
                note_loaded,
                TextureSlot::NoteAtlas,
                note_aw,
                note_ah,
                sprite,
                rect,
                [0.30, 0.94, 0.56, 1.0],
            );
        }

        let classify_effect = |kind: CompiledNoteKind| -> (EffectRecipe, [f32; 3]) {
            match kind {
                CompiledNoteKind::Single { flick: true, .. }
                | CompiledNoteKind::SlideNode { flick: true, .. } => {
                    (EffectRecipe::Flick, [1.0, 156.0 / 255.0, 184.0 / 255.0])
                }
                CompiledNoteKind::Single { skill: true, .. }
                | CompiledNoteKind::SlideNode { skill: true, .. } => {
                    (EffectRecipe::Skill, [1.0, 1.0, 64.0 / 255.0])
                }
                CompiledNoteKind::Directional { direction, .. } => {
                    let is_right = match direction {
                        Direction::Right => !config.mirror,
                        Direction::Left => config.mirror,
                    };
                    if is_right {
                        (EffectRecipe::Directional { dir_sign: 1.0 }, [250.0 / 255.0, 196.0 / 255.0, 170.0 / 255.0])
                    } else {
                        (EffectRecipe::Directional { dir_sign: -1.0 }, [214.0 / 255.0, 180.0 / 255.0, 250.0 / 255.0])
                    }
                }
                _ => (EffectRecipe::Tap, [124.0 / 255.0, 225.0 / 255.0, 225.0 / 255.0]),
            }
        };

        if let Some(j) = judge {
            for ev in j.snapshot().hit_effects() {
                if self.active_effects.len() >= 48 {
                    break;
                }
                let age = now_sec - ev.hit_time;
                if !(0.0..=SIM_SPRITE_EFFECT_DURATION).contains(&age) {
                    continue;
                }
                let (recipe, tint) = classify_effect(ev.kind);
                self.active_effects.push(ActiveHitEffect {
                    cx: metrics.lane_center_x(ev.lane, 1.0),
                    cy: metrics.lane_height,
                    age: age as f32,
                    tint,
                    recipe,
                });
            }
        } else {
            let mut idx = chart.notes.partition_point(|n| n.real_seconds <= now_sec);
            while idx > 0 && self.active_effects.len() < 48 {
                idx -= 1;
                let note = &chart.notes[idx];
                let age = now_sec - note.real_seconds;
                if age > SIM_SPRITE_EFFECT_DURATION {
                    break;
                }
                let (recipe, tint) = classify_effect(note.kind);
                self.active_effects.push(ActiveHitEffect {
                    cx: metrics.lane_center_x(note.lane, 1.0),
                    cy: metrics.lane_height,
                    age: age as f32,
                    tint,
                    recipe,
                });
            }
        }

        let push_centered_radial =
            |list: &mut SpriteBatchList, cx: f32, cy: f32, w_u: f32, h_u: f32, col: [f32; 3], alpha: f32| {
                let rw = w_u * su;
                let rh = h_u * su;
                list.push_quad(
                    TextureSlot::Procedural,
                    BlendKind::Additive,
                    ScreenRect::new(cx - rw * 0.5, cy - rh * 0.5, rw, rh),
                    RADIAL_CIRCLE_UV,
                    [col[0], col[1], col[2], alpha],
                    0,
                );
            };

        let push_flick_circle_pair = |list: &mut SpriteBatchList, fx: ActiveHitEffect| {
            let u = (fx.age / 0.2).clamp(0.0, 1.0);
            let w_u = 1.5 * (1.0 - u);
            push_centered_radial(list, fx.cx, fx.cy, w_u, 2.0 * (1.0 + 4.0 * u), fx.tint, 1.0);
            push_centered_radial(list, fx.cx, fx.cy, w_u, 2.0, [1.0, 1.0, 1.0], 1.0);
        };

        // Pass 2: All Procedural Additive radial-circle layers (`circle` / `white` / `flickCircle` / `dirSweep`).
        for i in 0..self.active_effects.len() {
            let fx = self.active_effects[i];
            match fx.recipe {
                EffectRecipe::Tap => {
                    let p = (fx.age / 0.6).clamp(0.0, 1.0);
                    let e = ease_out_cubic(p);
                    push_centered_radial(&mut self.post_band, fx.cx, fx.cy, 2.25 * e, 1.5 * e, fx.tint, 0.5 * (1.0 - ease_in_cubic(p)));
                    if fx.age < 0.3 {
                        let pw = (fx.age / 0.3).clamp(0.0, 1.0);
                        let ew = ease_out_cubic(pw);
                        push_centered_radial(&mut self.post_band, fx.cx, fx.cy, 2.25 * ew, 1.5 * ew, [1.0, 1.0, 1.0], 0.5 * (1.0 - ease_in_cubic(pw)));
                    }
                }
                EffectRecipe::Flick if fx.age < 0.2 => push_flick_circle_pair(&mut self.post_band, fx),
                EffectRecipe::Skill if fx.age < 0.3 => {
                    let pw = (fx.age / 0.3).clamp(0.0, 1.0);
                    let ew = ease_out_cubic(pw);
                    push_centered_radial(&mut self.post_band, fx.cx, fx.cy, 2.25 * ew, 1.5 * ew, [1.0, 1.0, 1.0], 0.5 * (1.0 - ease_in_cubic(pw)));
                }
                EffectRecipe::Directional { dir_sign } if fx.age < 0.2 => {
                    let u = (fx.age / 0.2).clamp(0.0, 1.0);
                    let t = ease_out_cubic(u);
                    let sweep_a = (1.0 - t).clamp(0.0, 1.0);
                    let angle = std::f32::consts::FRAC_PI_3 * dir_sign;
                    let sw = 1.5 * t * su;
                    let sh = 4.0 * t * su;
                    for col in [[fx.tint[0], fx.tint[1], fx.tint[2], sweep_a], [1.0, 1.0, 1.0, sweep_a]] {
                        self.post_band.push_bottom_rotated_quad(
                            TextureSlot::Procedural,
                            BlendKind::Additive,
                            fx.cx,
                            fx.cy,
                            sw,
                            sh,
                            angle,
                            RADIAL_CIRCLE_UV,
                            col,
                            0,
                        );
                    }
                    push_flick_circle_pair(&mut self.post_band, fx);
                }
                _ => {}
            }
        }

        // Pass 3: All `particles.png` Additive tiles (`beam`, `slot`, `skillBeam`, `star`, `arrow`, `ring`) + hold rings.
        let tile_uv = |col: u32, row: u32| UvRect {
            u0: (col as f32) * 0.25,
            v0: (row as f32) * 0.25,
            u1: ((col + 1) as f32) * 0.25,
            v1: ((row + 1) as f32) * 0.25,
        };
        let p_slot = if has_particles { TextureSlot::Particles } else { TextureSlot::Procedural };
        let p_mode = if has_particles { 1 } else { 0 };
        let p_uv = |col: u32, row: u32| -> UvRect {
            if has_particles { tile_uv(col, row) } else { RADIAL_CIRCLE_UV }
        };

        for i in 0..self.active_effects.len() {
            let fx = self.active_effects[i];
            let p6 = (fx.age / 0.6).clamp(0.0, 1.0);
            let e6 = ease_out_cubic(p6);
            let ring_a = 0.8 * (1.0 - ease_in_cubic(p6));

            match fx.recipe {
                EffectRecipe::Tap => {
                    if fx.age < 0.4 {
                        let a = 1.0 - ease_in_cubic((fx.age / 0.4).clamp(0.0, 1.0));
                        let bw = 1.33 * su;
                        let bh = 2.0 * su;
                        self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - bw * 0.5, fx.cy - bh, bw, bh), p_uv(0, 0), [fx.tint[0], fx.tint[1], fx.tint[2], a], p_mode);
                        self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - su * 0.5, fx.cy - su * 0.5, su, su), p_uv(1, 0), [fx.tint[0], fx.tint[1], fx.tint[2], a], p_mode);
                    }
                    let rw2 = 2.4 * e6 * su;
                    let rh2 = 1.6 * e6 * su;
                    self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - rw2 * 0.5, fx.cy - rh2 * 0.5, rw2, rh2), p_uv(2, 0), [fx.tint[0], fx.tint[1], fx.tint[2], ring_a], p_mode);
                }
                EffectRecipe::Flick => {
                    if fx.age < 0.4 {
                        let a = 1.0 - ease_in_cubic((fx.age / 0.4).clamp(0.0, 1.0));
                        self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - su * 0.5, fx.cy - su * 0.5, su, su), p_uv(1, 0), [fx.tint[0], fx.tint[1], fx.tint[2], a], p_mode);
                    }
                }
                EffectRecipe::Skill => {
                    if fx.age < 0.4 {
                        let a = 1.0 - ease_in_cubic((fx.age / 0.4).clamp(0.0, 1.0));
                        let bw = 0.6 * su;
                        let bh = 1.5 * su;
                        self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - bw * 0.5, fx.cy - bh, bw, bh), p_uv(3, 0), [fx.tint[0], fx.tint[1], fx.tint[2], a], p_mode);
                        self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - su * 0.5, fx.cy - su * 0.5, su, su), p_uv(1, 0), [fx.tint[0], fx.tint[1], fx.tint[2], a], p_mode);
                    }
                    let sw = 2.25 * e6 * su;
                    let sh = 1.5 * e6 * su;
                    self.post_band.push_quad(p_slot, BlendKind::Additive, ScreenRect::new(fx.cx - sw * 0.5, fx.cy - sh * 0.5, sw, sh), p_uv(0, 1), [fx.tint[0], fx.tint[1], fx.tint[2], ring_a], p_mode);
                }
                EffectRecipe::Directional { dir_sign } => {
                    let shift = e6 * dir_sign;
                    let a_arrow = 1.0 - ease_in_cubic(p6);
                    self.post_band.push_bottom_rotated_quad(
                        p_slot,
                        BlendKind::Additive,
                        fx.cx + shift * metrics.lane_width,
                        fx.cy,
                        su,
                        su,
                        std::f32::consts::FRAC_PI_2 * dir_sign,
                        p_uv(1, 1),
                        [fx.tint[0], fx.tint[1], fx.tint[2], a_arrow],
                        p_mode,
                    );
                }
            }
            // Common outer impact ring shared across all four hit recipes.
            let rw = 3.0 * e6 * su;
            let rh = 2.0 * e6 * su;
            self.post_band.push_quad(
                p_slot,
                BlendKind::Additive,
                ScreenRect::new(fx.cx - rw * 0.5, fx.cy - rh * 0.5, rw, rh),
                p_uv(2, 0),
                [fx.tint[0], fx.tint[1], fx.tint[2], ring_a],
                p_mode,
            );
        }

        // Empty-lane tap judgement-line slot glow (`particles.png` tile(1, 0), 0.4s decay, Ticket 19).
        if let Some(j) = judge {
            for ev in j.snapshot().empty_taps() {
                let raw_age = now_sec - ev.tap_time;
                if !(-0.02..=EMPTY_TAP_SLOT_DURATION).contains(&raw_age) {
                    continue;
                }
                let lane = ev.visual_lane as usize;
                if lane >= 7 {
                    continue;
                }
                let age = raw_age.max(0.0) as f32;
                let p = (age / (EMPTY_TAP_SLOT_DURATION as f32)).clamp(0.0, 1.0);
                let a = 1.0 - ease_in_cubic(p);
                let cx = metrics.visual_lane_center_x(lane as f32, 1.0);
                let cy = metrics.lane_height;
                self.post_band.push_quad(
                    p_slot,
                    BlendKind::Additive,
                    ScreenRect::new(cx - su * 0.5, cy - su * 0.5, su, su),
                    p_uv(1, 0),
                    [0.85, 0.94, 1.0, a],
                    p_mode,
                );
            }
        }

        // Hold rings (`connectionRing` + counter-rotating `rotatingRing` pair: 1.0x and 0.75x).
        let spin_rad = ((now_sec * std::f64::consts::TAU) % std::f64::consts::TAU) as f32;
        for hi in 0..holds_len {
            let (lane, _) = self.active_holds[hi];
            {
                let cx = metrics.lane_center_x(lane, 1.0);
                let cy = metrics.lane_height;
                if has_particles {
                    self.post_band.push_quad(
                        TextureSlot::Particles,
                        BlendKind::Additive,
                        ScreenRect::new(cx - su * 0.9, cy - su * 0.6, su * 1.8, su * 1.2),
                        tile_uv(2, 1),
                        [1.0, 1.0, 1.0, 1.0],
                        0,
                    );
                    let cyan = [124.0 / 255.0, 225.0 / 255.0, 225.0 / 255.0, 1.0];
                    self.post_band.push_rotated_quad(
                        TextureSlot::Particles,
                        BlendKind::Additive,
                        cx,
                        cy,
                        su,
                        su,
                        spin_rad,
                        SIM_HOLD_RING_SQUASH,
                        tile_uv(3, 1),
                        cyan,
                        1,
                    );
                    self.post_band.push_rotated_quad(
                        TextureSlot::Particles,
                        BlendKind::Additive,
                        cx,
                        cy,
                        su * 0.75,
                        su * 0.75,
                        -spin_rad,
                        SIM_HOLD_RING_SQUASH,
                        tile_uv(3, 1),
                        cyan,
                        1,
                    );
                } else {
                    self.post_band.push_quad(
                        TextureSlot::Procedural,
                        BlendKind::Additive,
                        ScreenRect::new(cx - su * 0.8, cy - su * 0.55, su * 1.6, su * 1.1),
                        RADIAL_CIRCLE_UV,
                        [0.30, 0.96, 0.72, 0.8],
                        0,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_hud(
        &mut self,
        chart: Option<&CompiledPlayChart>,
        packs: &VisualPackBundle,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        config: RenderConfig,
        safe_insets: SafeInsetsPx,
        touches: &ActiveTouchTracker,
        telemetry: FrameTelemetry,
        judge: Option<&JudgeEngine>,
    ) {
        let now_sec = telemetry.now_sec;
        let insets = safe_insets.sanitized();
        let hud = HudLayout::compute(metrics, insets);
        let s = hud.scale;

        let (
            hits,
            score,
            life,
            max_life,
            is_practice,
            last_judge_kind,
            last_hit_age,
            last_hit_stacked,
            fast_slow_bias,
        ) = if let Some(j) = judge {
            let snap = j.snapshot();
            let last = snap.last_judge;
            let jkind = last.map(|lj| match lj.grade {
                JudgeGrade::Perfect => JudgeKind::Perfect,
                JudgeGrade::Great => JudgeKind::Great,
                JudgeGrade::Good => JudgeKind::Good,
                JudgeGrade::Bad => JudgeKind::Bad,
                JudgeGrade::Miss => JudgeKind::Miss,
            });
            let age = last.map(|lj| (now_sec - lj.hit_time).max(0.0));
            let stacked = last.is_some_and(|lj| lj.stacked);
            let bias = last.and_then(|lj| if snap.show_fast_slow { lj.timing_bias } else { None });
            (
                snap.combo as usize,
                snap.score,
                snap.life,
                snap.max_life.max(1),
                snap.is_practice,
                jkind,
                age,
                stacked,
                bias,
            )
        } else {
            let (count, total_notes, age, stacked) = match chart {
                Some(c) if config.auto_play => {
                    let count = c.notes.partition_point(|n| n.real_seconds <= now_sec);
                    let age = if count > 0 {
                        Some((now_sec - c.notes[count - 1].real_seconds).max(0.0))
                    } else {
                        None
                    };
                    let stacked = count >= 2
                        && (c.notes[count - 1].real_seconds - c.notes[count - 2].real_seconds) <= 1.0;
                    (count, c.playable_note_count.max(1), age, stacked)
                }
                Some(c) => (0, c.playable_note_count.max(1), None, false),
                None => (0, 1, None, false),
            };
            let sc = if count >= total_notes && total_notes > 0 {
                1_000_000u32
            } else {
                ((1_000_000u64 * (count as u64)) / (total_notes as u64)) as u32
            };
            let jkind = age.map(|_| if config.auto_play { JudgeKind::Auto } else { JudgeKind::Perfect });
            (
                count,
                sc,
                config.life.min(config.max_life.max(1)),
                config.max_life.max(1),
                false,
                jkind,
                age,
                stacked,
                None,
            )
        };
        let score_frac = (score as f32) / 1_000_000.0;

        // 1. Score bar frame (4-slice; greyed out in practice mode per ADR-0002 §5).
        let score_frame_tint = if is_practice { [0.55, 0.55, 0.58, 0.85] } else { [1.0; 4] };
        if tex_dims.loaded[TextureSlot::ScoreBar as usize] {
            self.emit_four_slice_tinted(
                TextureSlot::ScoreBar,
                hud.score_box,
                593.0,
                132.0,
                &[(0.0, 60.0, false), (60.0, 190.0, true), (250.0, 310.0, true), (560.0, 33.0, false)],
                score_frame_tint,
            );
        } else {
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                hud.score_box,
                WHITE_UV,
                if is_practice { [0.22, 0.22, 0.25, 0.78] } else { [0.10, 0.14, 0.22, 0.85] },
                0,
            );
        }

        // 2. Score fill bar (exact 4-slice trough + rounded corners + full tier window UV + min grain).
        let band = hud.score_band;
        let fill_w = if score == 0 {
            0.0
        } else {
            (band.w * score_frac.clamp(0.0, 1.0)).max(band.h * 1.7).min(band.w)
        };
        if fill_w > 1.0 {
            let (tier_u0, tier_u1) = score_tier_uv_window(score_frac);
            let fill_rect = ScreenRect::new(band.x, band.y, fill_w, band.h);
            let radius = band.h * 0.15;
            if tex_dims.loaded[TextureSlot::ScoreFill as usize] {
                self.post_band.push_rounded_rect(
                    TextureSlot::ScoreFill,
                    BlendKind::Alpha,
                    fill_rect,
                    fill_rect.right(),
                    radius,
                    UvRect { u0: tier_u0, v0: 0.0, u1: tier_u1, v1: 1.0 },
                    [1.0; 4],
                );
            } else {
                self.post_band.push_rounded_rect(
                    TextureSlot::Procedural,
                    BlendKind::Alpha,
                    fill_rect,
                    fill_rect.right(),
                    radius,
                    WHITE_UV,
                    [0.92, 0.30, 0.56, 0.95],
                );
            }
            if score_frac >= 0.90 && tex_dims.loaded[TextureSlot::StarFlow as usize] {
                let star_sz = (17.0 * s).min(band.h * 0.85);
                let usable_span = (fill_w - star_sz).max(1.0);
                for k in 0..8 {
                    let speed = 0.22 + (((k * 37) % 11) as f32 / 11.0) * 0.26;
                    let phase = ((now_sec as f32 * speed + (k as f32) / 8.0) % 1.0) * usable_span;
                    let sx = band.x + phase;
                    let sy = band.y + band.h * (0.18 + 0.64 * (((k * 29) % 5) as f32 / 5.0)) - star_sz * 0.5;
                    self.post_band.push_quad(
                        TextureSlot::StarFlow,
                        BlendKind::Additive,
                        ScreenRect::new(sx, sy, star_sz, star_sz),
                        FULL_UV,
                        [1.0, 1.0, 1.0, 0.9],
                        0,
                    );
                }
            }
        }

        // 3. Smooth SDF tier letters ABOVE + downward `▽` ticks BELOW (Ticket 16 #4 + Round 2).
        // Cell 36x44 has ~74% cap height so box height ~band.h * 0.72 matches AAO-Editor's visual height.
        let glyph_h = (18.5 * s).min(band.h * 0.76);
        let glyph_w = glyph_h * (36.0 / 44.0);
        let tick_h = (9.5 * s).min(band.h * 0.36);
        let tick_w = tick_h * (36.0 / 44.0);
        let letter_y = band.y + band.h * 0.42 - glyph_h * 0.5;
        let tick_y = band.y + band.h * 0.84 - tick_h * 0.5;
        for (thr, label) in [(0.06f32, "C"), (0.27, "B"), (0.48, "A"), (0.69, "S"), (0.90, "SS")] {
            let tx = band.x + band.w * thr;
            let bytes = label.as_bytes();
            let step = glyph_w * 0.54;
            let total_w = glyph_w + ((bytes.len().saturating_sub(1)) as f32) * step;
            let x_start = tx - total_w * 0.5;
            for (ci, &ch) in bytes.iter().enumerate() {
                if let Some(uv) = rank_letter_uv(ch) {
                    self.post_band.push_quad(
                        TextureSlot::Procedural,
                        BlendKind::Alpha,
                        ScreenRect::new(x_start + (ci as f32) * step, letter_y, glyph_w, glyph_h),
                        uv,
                        if is_practice { [0.65, 0.65, 0.68, 0.50] } else { [1.0, 1.0, 1.0, 0.90] },
                        0,
                    );
                }
            }
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(tx - tick_w * 0.5, tick_y, tick_w, tick_h),
                RANK_TICK_UV,
                if is_practice { [0.65, 0.65, 0.68, 0.45] } else { [1.0, 1.0, 1.0, 0.88] },
                0,
            );
        }

        // 4. 7-digit score.
        self.text_buf.clear();
        let _ = write!(&mut self.text_buf, "{score:07}");
        let score_x = hud.score_box.x + hud.score_box.w * 0.12;
        let score_y = hud.score_box.y + hud.score_box.h * 0.62;
        let digit_h = 28.0 * s;
        let digit_step = digit_h * (5.0 / 7.0) * 1.3;
        let mut seen_nonzero = false;
        for (i, b) in self.text_buf.bytes().enumerate() {
            if b != b'0' || i == 6 {
                seen_nonzero = true;
            }
            let col = if is_practice { [0.58, 0.58, 0.62, 0.82] } else if seen_nonzero { [0.91, 0.25, 0.50, 1.0] } else { [0.78, 0.78, 0.80, 0.9] };
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(score_x + (i as f32) * digit_step, score_y, digit_h * (5.0 / 7.0), digit_h),
                glyph_uv(b),
                col,
                0,
            );
        }

        if config.auto_play && tex_dims.loaded[TextureSlot::AutoLive as usize] {
            let (aw, ah) = tex_dims.dims[TextureSlot::AutoLive as usize];
            let w = 260.0 * s;
            let h = w * (ah.max(1) as f32 / aw.max(1) as f32);
            self.post_band.push_quad(
                TextureSlot::AutoLive,
                BlendKind::Alpha,
                ScreenRect::new(hud.score_box.x, hud.score_box.bottom() + 8.0 * s, w, h),
                FULL_UV,
                [1.0; 4],
                0,
            );
        }

        // 5. Life bar frame + aligned rounded green gauge + `{life}/1000` green fraction text.
        if tex_dims.loaded[TextureSlot::LifeBar as usize] {
            self.emit_four_slice(
                TextureSlot::LifeBar,
                hud.life_box,
                540.0,
                115.0,
                &[(0.0, 78.0, false), (78.0, 180.0, true), (258.0, 230.0, true), (488.0, 52.0, false)],
            );
        } else {
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                hud.life_box,
                WHITE_UV,
                [0.10, 0.14, 0.22, 0.85],
                0,
            );
        }
        let life = life.min(max_life);
        let life_frac = (life as f32) / (max_life as f32);
        let life_rect = hud.life_fill_max;
        let life_clip_right = life_rect.x + life_rect.w * life_frac;
        if life > 0 {
            self.post_band.push_rounded_rect(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                life_rect,
                life_clip_right,
                hud.life_fill_radius,
                LIFE_GAUGE_UV,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
        self.text_buf.clear();
        let _ = write!(&mut self.text_buf, "{life}/{max_life}");
        let life_font_h = 18.0 * s;
        let life_text_x = hud.life_box.right() - 14.0 * hud.life_ky;
        let life_text_y = hud.life_box.y + hud.life_box.h * 0.79 - life_font_h * 0.5;
        self.post_band.push_bitmap_text_aligned(
            &self.text_buf,
            life_text_x,
            life_text_y,
            life_font_h,
            [0.235, 0.706, 0.290, 1.0],
            1.0,
        );

        if tex_dims.loaded[TextureSlot::Pause as usize] {
            self.post_band.push_quad(TextureSlot::Pause, BlendKind::Alpha, hud.pause_box, FULL_UV, [1.0; 4], 0);
        }

        // 6. Judge text + optional FAST/SLOW indicator (ADR-0002 §6).
        if let Some(age) = last_hit_age
            && let Some(kind) = last_judge_kind
            && age < 1.0
        {
            let pop = combo_pop_scale(age);
            let fade_in = if last_hit_stacked { 1.0 } else { (age / 0.04).clamp(0.0, 1.0) as f32 };
            let fade_out = ((1.0 - age) / 0.16).clamp(0.0, 1.0) as f32;
            let alpha = fade_in * fade_out;
            if alpha > 0.002 {
                let h = metrics.design_h * 0.056 * pop;
                let cx = metrics.center_x;
                let cy = metrics.lane_height - metrics.design_h * 0.105;
                if tex_dims.loaded[TextureSlot::JudgeAtlas as usize]
                    && let Some(region) = packs.game_ui.judge.regions.get(kind)
                {
                    let jw = packs.game_ui.judge.width.max(tex_dims.dims[TextureSlot::JudgeAtlas as usize].0).max(1);
                    let jh = packs.game_ui.judge.height.max(tex_dims.dims[TextureSlot::JudgeAtlas as usize].1).max(1);
                    let (u0, v0, u1, v1) = region.uv_bounds(jw, jh);
                    let w = h * (region.w / region.h.max(1.0));
                    self.post_band.push_quad(
                        TextureSlot::JudgeAtlas,
                        BlendKind::Alpha,
                        ScreenRect::new(cx - w * 0.5, cy - h * 0.5, w, h),
                        UvRect { u0, v0, u1, v1 },
                        [1.0, 1.0, 1.0, alpha],
                        0,
                    );
                } else if !config.auto_play {
                    let (label, col) = match kind {
                        JudgeKind::Perfect => ("PERFECT", [1.0, 0.88, 0.35, alpha]),
                        JudgeKind::Great => ("GREAT", [1.0, 0.45, 0.78, alpha]),
                        JudgeKind::Good => ("GOOD", [0.35, 0.90, 0.55, alpha]),
                        JudgeKind::Bad => ("BAD", [0.45, 0.65, 1.0, alpha]),
                        JudgeKind::Miss => ("MISS", [0.78, 0.78, 0.82, alpha]),
                        JudgeKind::Auto => ("AUTO", [0.45, 0.92, 1.0, alpha]),
                        JudgeKind::Fast => ("FAST", [0.35, 0.85, 1.0, alpha]),
                        JudgeKind::Slow => ("SLOW", [1.0, 0.48, 0.38, alpha]),
                    };
                    self.post_band.push_bitmap_text_aligned(label, cx, cy - h * 0.35, h * 0.7, col, 0.5);
                }

                if let Some(bias) = fast_slow_bias {
                    let fs_kind = match bias {
                        TimingBias::Fast => JudgeKind::Fast,
                        TimingBias::Slow => JudgeKind::Slow,
                    };
                    let fs_h = metrics.design_h * 0.030 * pop;
                    let fs_cy = cy - h * 0.78;
                    if tex_dims.loaded[TextureSlot::JudgeAtlas as usize]
                        && let Some(region) = packs.game_ui.judge.regions.get(fs_kind)
                    {
                        let jw = packs.game_ui.judge.width.max(tex_dims.dims[TextureSlot::JudgeAtlas as usize].0).max(1);
                        let jh = packs.game_ui.judge.height.max(tex_dims.dims[TextureSlot::JudgeAtlas as usize].1).max(1);
                        let (u0, v0, u1, v1) = region.uv_bounds(jw, jh);
                        let fs_w = fs_h * (region.w / region.h.max(1.0));
                        self.post_band.push_quad(
                            TextureSlot::JudgeAtlas,
                            BlendKind::Alpha,
                            ScreenRect::new(cx - fs_w * 0.5, fs_cy - fs_h * 0.5, fs_w, fs_h),
                            UvRect { u0, v0, u1, v1 },
                            [1.0, 1.0, 1.0, alpha],
                            0,
                        );
                    } else {
                        let (label, col) = match bias {
                            TimingBias::Fast => ("FAST", [0.35, 0.85, 1.0, alpha]),
                            TimingBias::Slow => ("SLOW", [1.0, 0.48, 0.38, alpha]),
                        };
                        self.post_band.push_bitmap_text_aligned(label, cx, fs_cy - fs_h * 0.4, fs_h * 0.85, col, 0.5);
                    }
                }
            }
        }

        // 7. Right COMBO counter (Preset B: `anchor_y = 0.35 * surface_h`).
        if hits > 0 {
            let pop = last_hit_age.map_or(1.0, combo_pop_scale);
            let anchor_x = metrics.center_x + metrics.design_w * 0.36;
            let anchor_y = metrics.surface_h * 0.35;
            let digit_w = metrics.surface_h * 0.088 * pop;
            let digit_h = metrics.surface_h * 0.118 * pop;
            self.text_buf.clear();
            let _ = write!(&mut self.text_buf, "{hits}");
            let count_digits = self.text_buf.len();
            if tex_dims.loaded[TextureSlot::Digits as usize] {
                let start_x = anchor_x - (count_digits as f32) * digit_w * 0.5;
                for (i, b) in self.text_buf.bytes().enumerate() {
                    let d = (b.saturating_sub(b'0')).min(9) as f32;
                    self.post_band.push_quad(
                        TextureSlot::Digits,
                        BlendKind::Alpha,
                        ScreenRect::new(start_x + (i as f32) * digit_w, anchor_y - digit_h * 0.5, digit_w, digit_h),
                        UvRect { u0: d * 0.1, v0: 0.0, u1: (d + 1.0) * 0.1, v1: 1.0 },
                        [1.0; 4],
                        0,
                    );
                }
            } else {
                self.post_band.push_bitmap_text_aligned(&self.text_buf, anchor_x, anchor_y - digit_h * 0.4, digit_h * 0.75, [1.0; 4], 0.5);
            }
            if tex_dims.loaded[TextureSlot::Combo as usize] {
                let lh = metrics.surface_h * 0.048 * pop;
                let lw = lh * (150.0 / 41.0);
                self.post_band.push_quad(
                    TextureSlot::Combo,
                    BlendKind::Alpha,
                    ScreenRect::new(anchor_x - lw * 0.5, anchor_y + digit_h * 0.48, lw, lh),
                    FULL_UV,
                    [1.0; 4],
                    0,
                );
            }
        }

        if config.show_debug_hud {
            let dbg_h = (metrics.surface_h * 0.024).clamp(12.0, 22.0);
            let dbg_x = insets.left + 20.0;
            let dbg_y = metrics.surface_h - insets.bottom - dbg_h * 3.2;
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(dbg_x - 8.0, dbg_y - 6.0, dbg_h * 42.0, dbg_h * 2.9),
                WHITE_UV,
                [0.03, 0.05, 0.10, 0.72],
                0,
            );
            self.text_buf.clear();
            let tier = match metrics.tier {
                StageTier::Tablet => "TAB",
                StageTier::Phone => "PHN",
            };
            let _ = write!(
                &mut self.text_buf,
                "FPS:{:3.0} {}x{} {} L{:.0}% TOUCH:{} (PEAK:{}) HIST:{} T:{:.1}",
                telemetry.fps,
                metrics.surface_w as u32,
                metrics.surface_h as u32,
                tier,
                metrics.judgement_line_ratio * 100.0,
                touches.active_count(),
                touches.peak_simultaneous(),
                touches.historical_events(),
                now_sec,
            );
            self.post_band.push_bitmap_text(&self.text_buf, dbg_x, dbg_y + dbg_h * 0.35, dbg_h, [0.72, 0.96, 1.0, 0.95], false);

            // Frame pacing split: `DL` = display-link, `ACQ` = swapchain acquire, `CPU` = build+submit, `WAIT` = vsync wait.
            self.text_buf.clear();
            let _ = write!(
                &mut self.text_buf,
                "DL:{:4.1} ACQ:{:4.1} CPU:{:4.1} WAIT:{:4.1}",
                telemetry.display_link_ms,
                telemetry.acquire_ms,
                telemetry.cpu_ms,
                telemetry.wait_ms,
            );
            self.post_band.push_bitmap_text(&self.text_buf, dbg_x, dbg_y + dbg_h * 1.55, dbg_h, [0.72, 0.96, 1.0, 0.95], false);
        }
    }

    fn emit_four_slice(
        &mut self,
        slot: TextureSlot,
        dest: ScreenRect,
        src_total_w: f32,
        src_total_h: f32,
        slices: &[(f32, f32, bool); 4],
    ) {
        self.emit_four_slice_tinted(slot, dest, src_total_w, src_total_h, slices, [1.0; 4]);
    }

    fn emit_four_slice_tinted(
        &mut self,
        slot: TextureSlot,
        dest: ScreenRect,
        src_total_w: f32,
        src_total_h: f32,
        slices: &[(f32, f32, bool); 4],
        color: [f32; 4],
    ) {
        let scale_y = dest.h / src_total_h.max(1.0);
        let fixed_w: f32 = slices.iter().filter(|s| !s.2).map(|s| s.1 * scale_y).sum();
        let flex_src_w: f32 = slices.iter().filter(|s| s.2).map(|s| s.1).sum();
        let flex_dst_w = (dest.w - fixed_w).max(0.0);
        let mut cur_x = dest.x;
        for &(sx, sw, is_flex) in slices {
            let w = if is_flex && flex_src_w > 0.0 {
                flex_dst_w * (sw / flex_src_w)
            } else {
                sw * scale_y
            };
            self.post_band.push_quad(
                slot,
                BlendKind::Alpha,
                ScreenRect::new(cur_x, dest.y, w, dest.h),
                UvRect { u0: sx / src_total_w, v0: 0.0, u1: (sx + sw) / src_total_w, v1: 1.0 },
                color,
                0,
            );
            cur_x += w;
        }
    }
}

const FULL_UV: UvRect = UvRect { u0: 0.0, v0: 0.0, u1: 1.0, v1: 1.0 };

fn score_tier_uv_window(frac: f32) -> (f32, f32) {
    if frac < 0.06 {
        (0.0, 0.16)
    } else if frac < 0.27 {
        (0.02, 0.30)
    } else if frac < 0.48 {
        (0.55, 1.0)
    } else if frac < 0.69 {
        (0.30, 0.80)
    } else if frac < 0.90 {
        (0.08, 0.92)
    } else {
        (0.0, 1.0)
    }
}

