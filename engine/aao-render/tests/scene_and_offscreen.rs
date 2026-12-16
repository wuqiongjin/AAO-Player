use std::path::PathBuf;

use aao_chart::{CompileOptions, compile_chart, parse_chart_json};
use aao_judge::{ActiveTouchTracker, TouchEvent, TouchPhase};
use aao_render::{
    BandBuilderScratch, BlendKind, FieldMetrics, FrameTelemetry, HudLayout, MAX_LIFE, PackRect, RenderConfig,
    SafeInsetsPx, SceneFrame, TextureDimensions, TextureSlot, VisualPackBundle,
    build_slide_band_vertices, render_offscreen_rgba8, strip_srgb_format,
};
use wgpu::TextureFormat;

#[test]
fn strip_srgb_enforces_unorm_blending_formats() {
    assert_eq!(strip_srgb_format(TextureFormat::Bgra8UnormSrgb), TextureFormat::Bgra8Unorm);
    assert_eq!(strip_srgb_format(TextureFormat::Rgba8UnormSrgb), TextureFormat::Rgba8Unorm);
    assert_eq!(strip_srgb_format(TextureFormat::Bgra8Unorm), TextureFormat::Bgra8Unorm);
}

#[test]
fn scene_batcher_keeps_o1_draw_calls_even_on_dense_stress_chart_150030() {
    let chart_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local-assets/test-media/charts/150030.json");
    let chart = if chart_path.exists() {
        let raw = std::fs::read_to_string(&chart_path).expect("read 150030");
        let parsed = parse_chart_json(&raw).expect("parse 150030");
        Some(compile_chart(&parsed, CompileOptions::default()))
    } else {
        None
    };

    let cfg = RenderConfig::default();
    let metrics = FieldMetrics::compute(2400, 1080, cfg);
    let packs = VisualPackBundle::default();
    let mut dims = TextureDimensions::default();
    dims.loaded[TextureSlot::Procedural as usize] = true;

    let mut touches = ActiveTouchTracker::new();
    for f in 0..6u32 {
        touches.apply(TouchEvent {
            pointer_id: f,
            phase: TouchPhase::Down,
            x_px: 500.0 + (f as f32) * 240.0,
            y_px: 880.0,
            host_time_ns: 1_000_000,
            is_historical: false,
        });
    }

    let mut scene = SceneFrame::new();
    let mut band_scratch = BandBuilderScratch::with_capacity();
    let mut band_verts = Vec::with_capacity(4096);

    let sample_time = 45.0;
    if let Some(ref c) = chart {
        let v = c.time_scale_timeline.visual_distance_at(sample_time);
        build_slide_band_vertices(c, &metrics, cfg, sample_time, v, &mut band_scratch, &mut band_verts);
    }

    scene.build(
        chart.as_ref(),
        &packs,
        &dims,
        &metrics,
        cfg,
        SafeInsetsPx { left: 80.0, top: 0.0, right: 40.0, bottom: 24.0 },
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: sample_time, is_playing: true, ..Default::default() },
    );

    let dc = scene.draw_call_count(!band_verts.is_empty());
    assert!(dc > 0 && dc <= 24, "expected O(1) draw calls <= 24, got {dc}");
    assert!(!scene.pre_band.vertices.is_empty());
    assert!(!scene.post_band.vertices.is_empty());
}

#[test]
fn opportunistic_wgpu_offscreen_render_smoke() {
    let packs = VisualPackBundle::default();
    let cfg = RenderConfig::default();
    match render_offscreen_rgba8(640, 360, None, &packs, cfg, 1.0) {
        Ok(pixels) => {
            assert_eq!(pixels.len(), 640 * 360 * 4);
            let non_zero = pixels.iter().any(|&b| b != 0);
            assert!(non_zero, "offscreen render produced all-zero frame");
        }
        Err(err) => {
            if std::env::var("AAO_REQUIRE_GPU").as_deref() == Ok("1") {
                panic!("AAO_REQUIRE_GPU=1 set but offscreen wgpu failed: {err}");
            }
            eprintln!("SKIP opportunistic_wgpu_offscreen_render_smoke (no GPU adapter): {err}");
        }
    }
}

#[test]
fn hud_life_and_all_hit_effect_variants_keep_o1_draw_calls_and_emit_expected_batches() {
    let raw = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 10.0, "lane": 0 },
        { "type": "Single", "beat": 10.0, "lane": 1, "flick": true },
        { "type": "Single", "beat": 10.0, "lane": 2, "skill": true },
        { "type": "Directional", "beat": 10.0, "lane": 3, "direction": "Left", "width": 1 },
        { "type": "Directional", "beat": 10.0, "lane": 4, "direction": "Right", "width": 1 },
        { "type": "Slide", "connections": [
            { "beat": 9.0, "lane": 5 },
            { "beat": 10.0, "lane": 5, "hidden": false },
            { "beat": 11.0, "lane": 6 }
        ] }
    ]"#;
    let parsed = parse_chart_json(raw).expect("parse mixed effect chart");
    let chart = compile_chart(&parsed, CompileOptions::default());

    let cfg = RenderConfig { life: 800, ..RenderConfig::default() };
    let metrics = FieldMetrics::compute(2388, 1668, cfg);
    let insets = SafeInsetsPx { left: 48.0, top: 24.0, right: 48.0, bottom: 20.0 };
    let hud = HudLayout::compute(&metrics, insets);
    let mut packs = VisualPackBundle::default();
    packs.note_skin.atlas_width = 2048;
    packs.note_skin.atlas_height = 2048;
    packs.note_skin.sprites.long = vec![Some(PackRect { x: 0.0, y: 0.0, w: 308.0, h: 120.0 }); 7];
    packs.note_skin.sprites.slide_among = Some(PackRect { x: 320.0, y: 0.0, w: 120.0, h: 120.0 });
    let mut dims = TextureDimensions::default();
    for slot_idx in 0..dims.loaded.len() {
        dims.loaded[slot_idx] = true;
    }

    let touches = ActiveTouchTracker::new();
    let mut scene = SceneFrame::new();
    let sample_time = 5.05; // 50ms after beat 10 (5.0s), inside 0.6s hit effect + mid-hold
    scene.build(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        insets,
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: sample_time, is_playing: true, ..Default::default() },
    );

    let dc = scene.draw_call_count(true);
    assert!(dc > 0 && dc <= 24, "expected O(1) draw calls <= 24, got {dc}");
    assert!(
        scene.post_band.batches.iter().any(|b| b.slot == TextureSlot::Particles && b.blend == BlendKind::Additive),
        "expected additive Particles batch for hit effects and hold rings"
    );
    assert!(
        scene.post_band.batches.iter().any(|b| b.slot == TextureSlot::NoteAtlas && b.blend == BlendKind::Alpha),
        "expected NoteAtlas alpha batch for hold cap at judgement line"
    );

    // Partial life 800/1000: green LifeGauge quad width inside life_fill_max should be ~80%.
    let mut life_fill_min_x = f32::INFINITY;
    let mut life_fill_max_x = f32::NEG_INFINITY;
    for batch in &scene.post_band.batches {
        if batch.slot == TextureSlot::Procedural && batch.blend == BlendKind::Alpha {
            let start = batch.vertex_start as usize;
            let end = start + batch.vertex_count as usize;
            for v in &scene.post_band.vertices[start..end] {
                let [x, y] = v.pos;
                let [u, tv] = v.uv;
                let luv = aao_render::font::LIFE_GAUGE_UV;
                if (luv.u0 - 1e-4..=luv.u1 + 1e-4).contains(&u)
                    && (luv.v0 - 1e-4..=luv.v1 + 1e-4).contains(&tv)
                    && x >= hud.life_fill_max.x - 1.0
                    && x <= hud.life_fill_max.right() + 1.0
                    && y >= hud.life_fill_max.y - 1.0
                    && y <= hud.life_fill_max.bottom() + 1.0
                {
                    life_fill_min_x = life_fill_min_x.min(x);
                    life_fill_max_x = life_fill_max_x.max(x);
                }
            }
        }
    }
    let measured_life_w = life_fill_max_x - life_fill_min_x;
    let expected_life_w = hud.life_fill_max.w * (800.0 / MAX_LIFE as f32);
    assert!(
        (measured_life_w - expected_life_w).abs() < 2.0,
        "expected 800/1000 life fill width {expected_life_w:.2}, got {measured_life_w:.2}"
    );
}

#[test]
fn procedural_atlas_bakes_two_tone_life_strip_and_outlined_rank_glyphs() {
    let atlas = aao_render::font::build_procedural_atlas_rgba();
    let w = aao_render::font::PROC_ATLAS_W as usize;
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * w + x) * 4;
        [atlas[i], atlas[i + 1], atlas[i + 2], atlas[i + 3]]
    };

    // Life gauge strip at x=150, y=0..64: top #6eff69 (110,255,105) vs bottom #47aa43 (71,170,67).
    assert_eq!(px(150, 8), [110, 255, 105, 255]);
    assert_eq!(px(150, 56), [71, 170, 67, 255]);

    // Rank letter 'C'/'B'/'A'/'S' cells must contain both pure white core and soft outlined border.
    for ch in *b"CBAS" {
        let uv = aao_render::font::rank_letter_uv(ch).expect("rank uv");
        let x0 = (uv.u0 * aao_render::font::PROC_ATLAS_W as f32).round() as usize;
        let x1 = (uv.u1 * aao_render::font::PROC_ATLAS_W as f32).round() as usize;
        let y0 = (uv.v0 * aao_render::font::PROC_ATLAS_H as f32).round() as usize;
        let y1 = (uv.v1 * aao_render::font::PROC_ATLAS_H as f32).round() as usize;
        let mut saw_white_core = false;
        let mut saw_soft_halo = false;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = px(x, y);
                if p[0] >= 250 && p[1] >= 250 && p[2] >= 250 && p[3] >= 250 {
                    saw_white_core = true;
                }
                if p[3] > 20 && p[3] < 200 && p[0] < 100 {
                    saw_soft_halo = true;
                }
            }
        }
        assert!(saw_white_core && saw_soft_halo, "rank glyph {} missing crisp white core or soft halo", ch as char);
    }
}

#[test]
fn manual_judge_mode_emits_hit_hold_fast_slow_and_practice_grey_score_in_o1_draw_calls() {
    use std::sync::Arc;
    use aao_audio::ClockAnchor;
    use aao_chart::{CompileOptions, compile_chart, parse_chart_json};
    use aao_judge::{JudgeEngine, JudgeViewport, TouchEvent, TouchPhase};
    use aao_render::{HudLayout, VisualPackBundle};

    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 2 },
        { "type": "Slide", "connections": [{ "beat": 2, "lane": 4 }, { "beat": 6, "lane": 4 }] }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(json).unwrap(), CompileOptions::default()));
    let cfg = RenderConfig {
        auto_play: false,
        practice_mode: true,
        show_fast_slow: true,
        ..RenderConfig::default()
    };
    let metrics = FieldMetrics::compute(1334, 750, cfg);
    let hud = HudLayout::compute(&metrics, SafeInsetsPx::default());
    let vp = JudgeViewport {
        surface_w: metrics.surface_w,
        surface_h: metrics.surface_h,
        center_x: metrics.center_x,
        lane_width: metrics.lane_width,
        hud_bottom_y: hud.score_box.bottom().max(hud.life_box.bottom()).max(hud.pause_box.bottom()),
        mirror: false,
    };

    let mut judge = JudgeEngine::new(cfg.judge_config());
    judge.load_chart(Some(Arc::clone(&chart)));
    let mut audio = Vec::new();
    let anchor = ClockAnchor::new(2_000_000_000, 1.07, 1.0, 0.0, 0.0, true, false);
    // Tap Single at +70ms (GREAT + SLOW) and start Slide at 1.07s
    let evs = [
        TouchEvent {
            pointer_id: 1,
            phase: TouchPhase::Down,
            x_px: metrics.lane_center_x(2.0, 1.0),
            y_px: 560.0,
            host_time_ns: 2_000_000_000,
            is_historical: false,
        },
        TouchEvent {
            pointer_id: 2,
            phase: TouchPhase::Down,
            x_px: metrics.lane_center_x(4.0, 1.0),
            y_px: 560.0,
            host_time_ns: 2_000_000_000,
            is_historical: false,
        },
    ];
    judge.step(&evs, anchor, 1.07, vp, &mut audio);
    assert!(judge.snapshot().is_practice);
    assert_eq!(judge.snapshot().score, 0);
    assert!(judge.snapshot().any_hold_active);
    assert!(!judge.is_note_visible(0));

    let mut scene = SceneFrame::new();
    let packs = VisualPackBundle::default();
    let tex_dims = TextureDimensions::default();
    let touches = ActiveTouchTracker::new();
    scene.build_with_judge(
        Some(&chart),
        &packs,
        &tex_dims,
        &metrics,
        cfg,
        SafeInsetsPx::default(),
        &touches,
        FrameTelemetry {
            fps: 120.0,
            now_sec: 1.15,
            is_playing: true,
            ..FrameTelemetry::default()
        },
        Some(&judge),
    );
    assert!(
        scene.draw_call_count(true) <= 12,
        "manual mode must stay O(1) draw calls, got {}",
        scene.draw_call_count(true)
    );
    assert!(!scene.post_band.vertices.is_empty());
}


#[test]
fn simultaneous_click_line_drops_judged_note_and_disappears_when_fewer_than_two_remain() {
    use std::sync::Arc;
    use aao_audio::ClockAnchor;
    use aao_judge::{JudgeEngine, JudgeViewport};

    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 4, "lane": 1 },
        { "type": "Single", "beat": 4, "lane": 3 },
        { "type": "Single", "beat": 4, "lane": 5 }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(json).unwrap(), CompileOptions::default()));
    let cfg = RenderConfig {
        auto_play: false,
        simultaneous_click_lines: true,
        ..RenderConfig::default()
    };
    let metrics = FieldMetrics::compute(1334, 750, cfg);
    let hud = HudLayout::compute(&metrics, SafeInsetsPx::default());
    let vp = JudgeViewport {
        surface_w: metrics.surface_w,
        surface_h: metrics.surface_h,
        center_x: metrics.center_x,
        lane_width: metrics.lane_width,
        hud_bottom_y: hud.score_box.bottom().max(hud.life_box.bottom()).max(hud.pause_box.bottom()),
        mirror: false,
    };

    let mut packs = VisualPackBundle::default();
    packs.note_skin.simultaneous_path = Some("sim.png".to_string());
    let mut dims = TextureDimensions::default();
    dims.loaded[TextureSlot::Simultaneous as usize] = true;
    dims.loaded[TextureSlot::Procedural as usize] = true;

    let sim_line_bounds = |scene: &SceneFrame| -> Option<(f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut found = false;
        for b in &scene.post_band.batches {
            if b.slot == TextureSlot::Simultaneous {
                found = true;
                let s = b.vertex_start as usize;
                let e = s + b.vertex_count as usize;
                for v in &scene.post_band.vertices[s..e] {
                    min_x = min_x.min(v.pos[0]);
                    max_x = max_x.max(v.pos[0]);
                }
            }
        }
        found.then_some((min_x, max_x))
    };

    let mut judge = JudgeEngine::new(cfg.judge_config());
    judge.load_chart(Some(Arc::clone(&chart)));
    let mut audio = Vec::new();
    let touches = ActiveTouchTracker::new();
    let mut scene = SceneFrame::new();

    // Before any hit (t=1.90s): line connects lanes 1..=5
    let a0 = ClockAnchor::new(1_900_000_000, 1.90, 1.0, 0.0, 0.0, true, false);
    judge.step(&[], a0, 1.90, vp, &mut audio);
    scene.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        SafeInsetsPx::default(),
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.90, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    let (x0, x1) = sim_line_bounds(&scene).expect("3-note chord line must be visible");
    let app_a = aao_render::approach_a(1.90 - 2.0, aao_render::approach_seconds(cfg.note_speed));
    assert!((x0 - metrics.lane_center_x(1.0, app_a)).abs() < 1.0);
    assert!((x1 - metrics.lane_center_x(5.0, app_a)).abs() < 1.0);

    // Hit lane 1 early at t=1.92s (-80ms) -> line must shrink to connect lanes 3..=5 only!
    let a1 = ClockAnchor::new(1_920_000_000, 1.92, 1.0, 0.0, 0.0, true, false);
    judge.step(
        &[TouchEvent {
            pointer_id: 1,
            phase: TouchPhase::Down,
            x_px: metrics.lane_center_x(1.0, 1.0),
            y_px: 560.0,
            host_time_ns: 1_920_000_000,
            is_historical: false,
        }],
        a1,
        1.92,
        vp,
        &mut audio,
    );
    scene.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        SafeInsetsPx::default(),
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.92, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    let (sx0, sx1) = sim_line_bounds(&scene).expect("remaining 2-note chord line must shrink to lanes 3..=5");
    let app_a1 = aao_render::approach_a(1.92 - 2.0, aao_render::approach_seconds(cfg.note_speed));
    assert!((sx0 - metrics.lane_center_x(3.0, app_a1)).abs() < 1.0);
    assert!((sx1 - metrics.lane_center_x(5.0, app_a1)).abs() < 1.0);

    // Hit lane 3 early at t=1.94s -> only lane 5 left (< 2) -> line must disappear completely!
    let a2 = ClockAnchor::new(1_940_000_000, 1.94, 1.0, 0.0, 0.0, true, false);
    judge.step(
        &[TouchEvent {
            pointer_id: 2,
            phase: TouchPhase::Down,
            x_px: metrics.lane_center_x(3.0, 1.0),
            y_px: 560.0,
            host_time_ns: 1_940_000_000,
            is_historical: false,
        }],
        a2,
        1.94,
        vp,
        &mut audio,
    );
    scene.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        SafeInsetsPx::default(),
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.94, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    assert!(sim_line_bounds(&scene).is_none(), "simultaneous line must disappear when < 2 unjudged notes remain");
}

#[test]
fn active_touches_do_not_emit_debug_lane_glow_or_touch_circles() {
    let cfg = RenderConfig::default();
    let metrics = FieldMetrics::compute(2400, 1080, cfg);
    let packs = VisualPackBundle::default();
    let mut dims = TextureDimensions::default();
    dims.loaded[TextureSlot::Procedural as usize] = true;
    let insets = SafeInsetsPx { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
    let telem = FrameTelemetry { fps: 120.0, now_sec: 1.0, is_playing: true, ..Default::default() };

    let empty_touches = ActiveTouchTracker::new();
    let mut scene_empty = SceneFrame::new();
    scene_empty.build(None, &packs, &dims, &metrics, cfg, insets, &empty_touches, telem);

    let mut active_touches = ActiveTouchTracker::new();
    for f in 0..3u32 {
        active_touches.apply(TouchEvent {
            pointer_id: f,
            phase: TouchPhase::Down,
            x_px: metrics.lane_center_x(2.0 + f as f64, 1.0),
            y_px: metrics.lane_height,
            host_time_ns: 1_000_000,
            is_historical: false,
        });
    }
    let mut scene_touched = SceneFrame::new();
    scene_touched.build(None, &packs, &dims, &metrics, cfg, insets, &active_touches, telem);

    assert_eq!(
        scene_touched.pre_band.vertices.len(),
        scene_empty.pre_band.vertices.len(),
        "active touches must not emit permanent cyan debug lane glow under slide bands"
    );
    assert_eq!(
        scene_touched.post_band.vertices.len(),
        scene_empty.post_band.vertices.len(),
        "active touches must not emit debug playline/fingertip circles"
    );
}


#[test]
fn issue19_empty_lane_tap_emits_transient_lane_flash_and_slot_glow_then_decays() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":120},
            {"type":"Single","beat":20,"lane":0}
        ]"#,
    )
    .expect("parse chart");
    let chart = std::sync::Arc::new(compile_chart(&parsed, CompileOptions::default()));

    let cfg = RenderConfig { auto_play: false, ..RenderConfig::default() };
    let metrics = FieldMetrics::compute(2400, 1080, cfg);
    let packs = VisualPackBundle::default();
    let mut dims = TextureDimensions::default();
    dims.loaded[TextureSlot::Procedural as usize] = true;
    dims.loaded[TextureSlot::Particles as usize] = true;
    let insets = SafeInsetsPx::default();

    let vp = aao_judge::JudgeViewport {
        surface_w: metrics.surface_w,
        surface_h: metrics.surface_h,
        center_x: metrics.center_x,
        lane_width: metrics.lane_width,
        hud_bottom_y: 0.0,
        mirror: cfg.mirror,
    };

    let mut judge = aao_judge::JudgeEngine::new(aao_judge::JudgeConfig::default());
    judge.load_chart(Some(std::sync::Arc::clone(&chart)));
    let mut audio = Vec::new();
    let mut touches = ActiveTouchTracker::new();

    // Baseline frame before any tap.
    let mut scene_base = SceneFrame::new();
    scene_base.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        insets,
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.0, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    let base_pre = scene_base.pre_band.vertices.len();
    let base_post = scene_base.post_band.vertices.len();

    // Empty-lane tap on visual lane 2 at t = 1.0s (finger stays held down!).
    let down = TouchEvent {
        pointer_id: 7,
        phase: TouchPhase::Down,
        x_px: metrics.visual_lane_center_x(2.0, 1.0),
        y_px: metrics.lane_height,
        host_time_ns: 1_000_000_000,
        is_historical: false,
    };
    touches.apply(down);
    let anchor = aao_audio::ClockAnchor::new(1_000_000_000, 1.0, 1.0, 0.0, 0.0, true, false);
    judge.step(&[down], anchor, 1.0, vp, &mut audio);

    // At t = 1.05s: both 0.2s lane flash (pre_band) and 0.4s slot glow (post_band) are active.
    let mut scene_005 = SceneFrame::new();
    scene_005.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        insets,
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.05, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    assert_eq!(scene_005.pre_band.vertices.len(), base_pre + 6, "empty tap must emit 1 lane-flash quad");
    assert_eq!(scene_005.post_band.vertices.len(), base_post + 6, "empty tap must emit 1 slot-glow quad");
    let single_tap_draws = scene_005.draw_call_count(false);
    assert!(single_tap_draws <= 24);

    // Adding a second empty tap on another lane must batch into the exact same draw calls (O(1)).
    let down2 = TouchEvent {
        pointer_id: 8,
        phase: TouchPhase::Down,
        x_px: metrics.visual_lane_center_x(4.0, 1.0),
        y_px: metrics.lane_height,
        host_time_ns: 1_000_000_000,
        is_historical: false,
    };
    judge.step(&[down2], anchor, 1.0, vp, &mut audio);
    let mut scene_two_taps = SceneFrame::new();
    scene_two_taps.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        insets,
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.05, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    assert_eq!(scene_two_taps.pre_band.vertices.len(), base_pre + 12);
    assert_eq!(scene_two_taps.post_band.vertices.len(), base_post + 12);
    assert_eq!(
        scene_two_taps.draw_call_count(false),
        single_tap_draws,
        "multiple empty taps must not add extra draw calls"
    );

    // At t = 1.25s: 0.2s lane flash has decayed away, 0.4s slot glow is still visible.
    let mut scene_025 = SceneFrame::new();
    scene_025.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        insets,
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.25, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    assert_eq!(scene_025.pre_band.vertices.len(), base_pre, "0.2s lane flash must decay even while held");
    assert_eq!(scene_025.post_band.vertices.len(), base_post + 12, "0.4s slot glows must still be active at 0.25s");

    // At t = 1.45s: both lane flash and slot glow have decayed to zero while finger is still held.
    let mut scene_045 = SceneFrame::new();
    scene_045.build_with_judge(
        Some(&chart),
        &packs,
        &dims,
        &metrics,
        cfg,
        insets,
        &touches,
        FrameTelemetry { fps: 120.0, now_sec: 1.45, is_playing: true, ..Default::default() },
        Some(&judge),
    );
    assert_eq!(scene_045.pre_band.vertices.len(), base_pre);
    assert_eq!(scene_045.post_band.vertices.len(), base_post);
}
