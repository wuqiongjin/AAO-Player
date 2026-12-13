//! Pure CPU O(1)-draw-call scene batcher for AAO Player's 120Hz `wgpu` renderer.

use std::fmt::Write;

use aao_chart::{CompiledNoteKind, CompiledPlayChart, Direction, SlideNodeRole};
use aao_judge::ActiveTouchTracker;
use bytemuck::{Pod, Zeroable};

use crate::assets::{JudgeKind, PackRect, VisualPackBundle};
use crate::config::{RenderConfig, SafeInsetsPx};
use crate::font::{RADIAL_CIRCLE_UV, SOFT_BEAM_UV, UvRect, WHITE_UV, glyph_uv, tick_triangle_uv};
use crate::geometry::{
    FieldMetrics, SIM_HOLD_RING_SQUASH, SIM_LANE_FLASH_ALPHA, SIM_LANE_FLASH_DURATION,
    SIM_SPRITE_EFFECT_DURATION, ScreenRect, StageTier, approach_a, approach_seconds,
    combo_pop_scale, ease_in_cubic, ease_out_cubic, is_visual_in_window,
};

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
        let start = self.vertices.len() as u32;
        let v0 = SpriteVertex { pos: [pts[0].0, pts[0].1], uv: [uvs[0].0, uvs[0].1], color, mode };
        let v1 = SpriteVertex { pos: [pts[1].0, pts[1].1], uv: [uvs[1].0, uvs[1].1], color, mode };
        let v2 = SpriteVertex { pos: [pts[2].0, pts[2].1], uv: [uvs[2].0, uvs[2].1], color, mode };
        let v3 = SpriteVertex { pos: [pts[3].0, pts[3].1], uv: [uvs[3].0, uvs[3].1], color, mode };
        self.vertices.extend_from_slice(&[v0, v1, v3, v1, v2, v3]);

        if let Some(last) = self.batches.last_mut()
            && last.slot == slot
            && last.blend == blend
            && last.vertex_start + last.vertex_count == start
        {
            last.vertex_count += 6;
        } else {
            self.batches.push(SpriteBatch {
                slot,
                blend,
                vertex_start: start,
                vertex_count: 6,
            });
        }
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

    pub fn push_bitmap_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        char_h: f32,
        color: [f32; 4],
        align_right: bool,
    ) {
        let char_w = char_h * (5.0 / 7.0);
        let step = char_w * 1.25;
        let total_w = if text.is_empty() {
            0.0
        } else {
            (text.len() as f32) * step - (step - char_w)
        };
        let mut cur_x = if align_right { x - total_w } else { x };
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

pub struct SceneFrame {
    pub pre_band: SpriteBatchList,
    pub post_band: SpriteBatchList,
    visible_notes: Vec<(usize, f64)>,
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
        self.pre_band.clear();
        self.post_band.clear();
        self.visible_notes.clear();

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
        }

        let mut touch_lane_active = [false; 7];
        for touch in touches.active_touches() {
            if let Some(lane) = metrics.visual_lane_at_x_px(touch.x_px) {
                touch_lane_active[lane] = true;
            }
        }

        let beam_uvs = [
            (SOFT_BEAM_UV.u0, SOFT_BEAM_UV.v0),
            (SOFT_BEAM_UV.u0, SOFT_BEAM_UV.v1),
            (SOFT_BEAM_UV.u1, SOFT_BEAM_UV.v1),
            (SOFT_BEAM_UV.u1, SOFT_BEAM_UV.v0),
        ];
        for lane in 0..7usize {
            let flash = lane_flash_alpha[lane];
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
            if touch_lane_active[lane] {
                self.pre_band.push_quad_pts(
                    TextureSlot::Procedural,
                    BlendKind::Additive,
                    metrics.lane_flash_quad(lane),
                    beam_uvs,
                    [0.18, 0.88, 1.0, 0.55],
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
                self.emit_simultaneous_lines(chart, tex_dims, metrics, now_sec, now_visual, duration);
            }
            self.emit_notes(chart, packs, tex_dims, metrics, config, now_sec, now_visual, duration);
            if config.auto_play {
                self.emit_auto_effects_and_holds(chart, tex_dims, metrics, now_sec);
            }
        }

        for touch in touches.active_touches() {
            let r = metrics.lane_width * 0.42;
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Additive,
                ScreenRect::new(touch.x_px - r, metrics.lane_height - r * 0.7, r * 2.0, r * 1.4),
                RADIAL_CIRCLE_UV,
                [0.25, 0.95, 1.0, 0.9],
                0,
            );
            let fr = (metrics.surface_h * 0.032).max(16.0);
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Additive,
                ScreenRect::new(touch.x_px - fr, touch.y_px - fr, fr * 2.0, fr * 2.0),
                RADIAL_CIRCLE_UV,
                [1.0, 0.45, 0.78, 0.75],
                0,
            );
        }

        self.emit_hud(chart, packs, tex_dims, metrics, config, safe_insets, touches, telemetry);
    }

    fn emit_simultaneous_lines(
        &mut self,
        chart: &CompiledPlayChart,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        now_sec: f64,
        now_visual: f64,
        duration: f64,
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
                || !is_visual_in_window(line.visual_distance, now_visual, duration, 0.0)
            {
                continue;
            }
            let start = line.lanes_start as usize;
            let end = start + line.lanes_len as usize;
            let Some(lanes) = chart.simultaneous_lanes_pool.get(start..end) else {
                continue;
            };
            if lanes.len() < 2 {
                continue;
            }
            let a = approach_a(now_visual - line.visual_distance, duration);
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            for &lane in lanes {
                let x = metrics.lane_center_x(lane, a);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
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
    ) {
        let past_grace = if config.auto_play { 0.0 } else { 0.14 };
        for (idx, note) in chart.notes.iter().enumerate() {
            if config.auto_play && note.real_seconds < now_sec {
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

    fn emit_auto_effects_and_holds(
        &mut self,
        chart: &CompiledPlayChart,
        tex_dims: &TextureDimensions,
        metrics: &FieldMetrics,
        now_sec: f64,
    ) {
        let has_particles = tex_dims.loaded[TextureSlot::Particles as usize];
        let tile_uv = |col: u32, row: u32| UvRect {
            u0: (col as f32) * 0.25,
            v0: (row as f32) * 0.25,
            u1: ((col + 1) as f32) * 0.25,
            v1: ((row + 1) as f32) * 0.25,
        };

        let mut idx = chart.notes.partition_point(|n| n.real_seconds <= now_sec);
        let mut emitted = 0usize;
        while idx > 0 && emitted < 48 {
            idx -= 1;
            let note = &chart.notes[idx];
            let age = now_sec - note.real_seconds;
            if age > SIM_SPRITE_EFFECT_DURATION {
                break;
            }
            emitted += 1;
            let p = (age / SIM_SPRITE_EFFECT_DURATION).clamp(0.0, 1.0) as f32;
            let fade = 1.0 - ease_in_cubic(p);
            let expand = ease_out_cubic(p);
            let cx = metrics.lane_center_x(note.lane, 1.0);
            let cy = metrics.lane_height;
            let tint = match note.kind {
                CompiledNoteKind::Single { flick: true, .. }
                | CompiledNoteKind::SlideNode { flick: true, .. } => [1.0, 0.32, 0.68],
                CompiledNoteKind::Single { skill: true, .. }
                | CompiledNoteKind::SlideNode { skill: true, .. } => [1.0, 0.88, 0.25],
                CompiledNoteKind::Directional { direction: Direction::Left, .. } => [0.76, 0.44, 1.0],
                CompiledNoteKind::Directional { direction: Direction::Right, .. } => [1.0, 0.62, 0.22],
                _ => [0.24, 0.90, 1.0],
            };
            let rw = metrics.lane_width * metrics.note_size * (1.2 + 1.8 * expand);
            let rh = rw * SIM_HOLD_RING_SQUASH;
            if has_particles {
                self.post_band.push_quad(
                    TextureSlot::Particles,
                    BlendKind::Additive,
                    ScreenRect::new(cx - rw * 0.5, cy - rh * 0.5, rw, rh),
                    tile_uv(0, 1),
                    [tint[0], tint[1], tint[2], 0.85 * fade],
                    1,
                );
            } else {
                self.post_band.push_quad(
                    TextureSlot::Procedural,
                    BlendKind::Additive,
                    ScreenRect::new(cx - rw * 0.5, cy - rh * 0.5, rw, rh),
                    RADIAL_CIRCLE_UV,
                    [tint[0], tint[1], tint[2], 0.7 * fade],
                    0,
                );
            }
        }

        let spin_rad = ((now_sec * std::f64::consts::TAU) % std::f64::consts::TAU) as f32;
        for band in &chart.bands {
            let t_lo = band.t0.min(band.t1);
            let t_hi = band.t0.max(band.t1);
            if now_sec >= t_lo && now_sec <= t_hi {
                let cx = metrics.lane_center_x(band.lane_at_time(now_sec), 1.0);
                let cy = metrics.lane_height;
                let r = metrics.lane_width * metrics.note_size;
                if has_particles {
                    self.post_band.push_quad(
                        TextureSlot::Particles,
                        BlendKind::Additive,
                        ScreenRect::new(cx - r * 0.9, cy - r * 0.6, r * 1.8, r * 1.2),
                        tile_uv(2, 1),
                        [1.0, 1.0, 1.0, 0.95],
                        0,
                    );
                    self.post_band.push_rotated_quad(
                        TextureSlot::Particles,
                        BlendKind::Additive,
                        cx,
                        cy,
                        r,
                        r,
                        spin_rad,
                        SIM_HOLD_RING_SQUASH,
                        tile_uv(3, 1),
                        [0.30, 0.96, 0.72, 0.95],
                        1,
                    );
                } else {
                    self.post_band.push_quad(
                        TextureSlot::Procedural,
                        BlendKind::Additive,
                        ScreenRect::new(cx - r * 0.8, cy - r * 0.55, r * 1.6, r * 1.1),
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
    ) {
        let now_sec = telemetry.now_sec;
        let insets = safe_insets.sanitized();
        let usable_w = (metrics.surface_w - insets.left - insets.right).max(320.0);
        let s = (usable_w / 1920.0).min(metrics.surface_h / 1080.0);
        let top_y = insets.top + 22.0 * s;

        let (hits, total_notes, last_hit_age) = match chart {
            Some(c) if config.auto_play => {
                let count = c.notes.partition_point(|n| n.real_seconds <= now_sec);
                let age = if count > 0 {
                    Some((now_sec - c.notes[count - 1].real_seconds).max(0.0))
                } else {
                    None
                };
                (count, c.playable_note_count.max(1), age)
            }
            Some(c) => (0, c.playable_note_count.max(1), None),
            None => (0, 1, None),
        };
        let score = if hits >= total_notes && total_notes > 0 {
            1_000_000u32
        } else {
            ((1_000_000u64 * (hits as u64)) / (total_notes as u64)) as u32
        };
        let score_frac = (score as f32) / 1_000_000.0;

        let box_x = insets.left + 28.0 * s;
        let box_w = 652.0 * s;
        let box_h = 105.0 * s;
        if tex_dims.loaded[TextureSlot::ScoreBar as usize] {
            self.emit_four_slice(
                TextureSlot::ScoreBar,
                ScreenRect::new(box_x, top_y, box_w, box_h),
                593.0,
                132.0,
                &[(0.0, 60.0, false), (60.0, 190.0, true), (250.0, 310.0, true), (560.0, 33.0, false)],
            );
        } else {
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(box_x, top_y, box_w, box_h),
                WHITE_UV,
                [0.10, 0.14, 0.22, 0.85],
                0,
            );
        }

        let band_x = box_x + box_w * (64.0 / 593.0);
        let band_y = top_y + box_h * (10.0 / 132.0);
        let band_w = box_w * (521.0 / 593.0);
        let band_h = box_h * (41.0 / 132.0);
        let fill_w = band_w * score_frac.clamp(0.0, 1.0);
        if fill_w > 1.0 {
            let (tier_u0, tier_u1) = score_tier_uv_window(score_frac);
            if tex_dims.loaded[TextureSlot::ScoreFill as usize] {
                self.post_band.push_quad(
                    TextureSlot::ScoreFill,
                    BlendKind::Alpha,
                    ScreenRect::new(band_x, band_y, fill_w, band_h),
                    UvRect {
                        u0: tier_u0,
                        v0: 0.0,
                        u1: tier_u0 + (tier_u1 - tier_u0) * score_frac.clamp(0.0, 1.0),
                        v1: 1.0,
                    },
                    [1.0; 4],
                    0,
                );
            } else {
                self.post_band.push_quad(
                    TextureSlot::Procedural,
                    BlendKind::Alpha,
                    ScreenRect::new(band_x, band_y, fill_w, band_h),
                    WHITE_UV,
                    [0.92, 0.30, 0.56, 0.95],
                    0,
                );
            }
            if score_frac >= 0.90 && tex_dims.loaded[TextureSlot::StarFlow as usize] {
                let star_sz = 18.0 * s;
                for k in 0..6 {
                    let phase = ((now_sec as f32 * 0.45 + (k as f32) / 6.0) % 1.0) * fill_w;
                    let sx = band_x + phase - star_sz * 0.5;
                    let sy = band_y + band_h * (0.25 + 0.5 * (((k * 37) % 10) as f32 / 10.0)) - star_sz * 0.5;
                    self.post_band.push_quad(
                        TextureSlot::StarFlow,
                        BlendKind::Additive,
                        ScreenRect::new(sx, sy, star_sz, star_sz),
                        FULL_UV,
                        [1.0, 1.0, 1.0, 0.85],
                        0,
                    );
                }
            }
        }

        for (thr, label) in [(0.06f32, "C"), (0.27, "B"), (0.48, "A"), (0.69, "S"), (0.90, "SS")] {
            let tx = band_x + band_w * thr;
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(tx - 4.0 * s, band_y + 2.0 * s, 8.0 * s, 6.0 * s),
                tick_triangle_uv(),
                [1.0, 1.0, 1.0, 0.85],
                0,
            );
            self.post_band.push_bitmap_text(
                label,
                tx - (label.len() as f32) * 5.0 * s,
                band_y + 12.0 * s,
                13.0 * s,
                [1.0, 1.0, 1.0, 0.8],
                false,
            );
        }

        self.text_buf.clear();
        let _ = write!(&mut self.text_buf, "{score:07}");
        let score_x = box_x + box_w * 0.14;
        let score_y = top_y + box_h * 0.62;
        let digit_h = 28.0 * s;
        let digit_step = digit_h * (5.0 / 7.0) * 1.3;
        let mut seen_nonzero = false;
        for (i, b) in self.text_buf.bytes().enumerate() {
            if b != b'0' || i == 6 {
                seen_nonzero = true;
            }
            let col = if seen_nonzero { [0.91, 0.25, 0.50, 1.0] } else { [0.78, 0.78, 0.80, 0.9] };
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
                ScreenRect::new(box_x, top_y + box_h + 8.0 * s, w, h),
                FULL_UV,
                [1.0; 4],
                0,
            );
        }

        let pause_sz = 78.0 * s;
        let pause_x = metrics.surface_w - insets.right - 28.0 * s - pause_sz;
        let life_w = 340.0 * s;
        let life_h = 80.0 * s;
        let life_x = pause_x - 16.0 * s - life_w;
        if tex_dims.loaded[TextureSlot::LifeBar as usize] {
            self.emit_four_slice(
                TextureSlot::LifeBar,
                ScreenRect::new(life_x, top_y, life_w, life_h),
                540.0,
                115.0,
                &[(0.0, 78.0, false), (78.0, 180.0, true), (258.0, 230.0, true), (488.0, 52.0, false)],
            );
        } else {
            self.post_band.push_quad(
                TextureSlot::Procedural,
                BlendKind::Alpha,
                ScreenRect::new(life_x, top_y, life_w, life_h),
                WHITE_UV,
                [0.10, 0.14, 0.22, 0.85],
                0,
            );
        }
        let gx = life_x + life_w * (82.0 / 540.0);
        let gy = top_y + life_h * (13.0 / 115.0);
        let gw = life_w * (443.0 / 540.0);
        let gh = life_h * (42.0 / 115.0);
        self.post_band.push_quad(TextureSlot::Procedural, BlendKind::Alpha, ScreenRect::new(gx, gy, gw, gh * 0.46), WHITE_UV, [0.43, 1.0, 0.41, 1.0], 0);
        self.post_band.push_quad(TextureSlot::Procedural, BlendKind::Alpha, ScreenRect::new(gx, gy + gh * 0.46, gw, gh * 0.54), WHITE_UV, [0.28, 0.67, 0.26, 1.0], 0);
        self.post_band.push_bitmap_text("1000", life_x + life_w * 0.88, top_y + life_h * 0.65, 18.0 * s, [0.20, 0.22, 0.28, 0.95], true);

        if tex_dims.loaded[TextureSlot::Pause as usize] {
            self.post_band.push_quad(TextureSlot::Pause, BlendKind::Alpha, ScreenRect::new(pause_x, top_y, pause_sz, pause_sz), FULL_UV, [1.0; 4], 0);
        }

        if let Some(age) = last_hit_age
            && age < 0.9
            && tex_dims.loaded[TextureSlot::JudgeAtlas as usize]
        {
            let kind = if config.auto_play { JudgeKind::Auto } else { JudgeKind::Perfect };
            if let Some(region) = packs.game_ui.judge.regions.get(kind) {
                let jw = packs.game_ui.judge.width.max(tex_dims.dims[TextureSlot::JudgeAtlas as usize].0).max(1);
                let jh = packs.game_ui.judge.height.max(tex_dims.dims[TextureSlot::JudgeAtlas as usize].1).max(1);
                let (u0, v0, u1, v1) = region.uv_bounds(jw, jh);
                let pop = combo_pop_scale(age);
                let alpha = if age > 0.74 { ((0.9 - age) / 0.16).clamp(0.0, 1.0) as f32 } else { 1.0 };
                let h = metrics.surface_h * 0.075 * pop;
                let w = h * (region.w / region.h.max(1.0));
                let cx = metrics.center_x;
                let cy = metrics.lane_height - metrics.surface_h * 0.11;
                self.post_band.push_quad(
                    TextureSlot::JudgeAtlas,
                    BlendKind::Alpha,
                    ScreenRect::new(cx - w * 0.5, cy - h * 0.5, w, h),
                    UvRect { u0, v0, u1, v1 },
                    [1.0, 1.0, 1.0, alpha],
                    0,
                );
            }
        }

        if hits > 0 {
            let pop = last_hit_age.map_or(1.0, combo_pop_scale);
            let anchor_x = metrics.center_x + metrics.design_w * 0.36;
            let anchor_y = metrics.surface_h * 0.44;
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
                self.post_band.push_bitmap_text(&self.text_buf, anchor_x + (count_digits as f32) * digit_w * 0.35, anchor_y - digit_h * 0.4, digit_h * 0.75, [1.0; 4], true);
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
                [1.0; 4],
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
