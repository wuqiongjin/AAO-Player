use std::path::PathBuf;

use aao_chart::{CompileOptions, compile_chart, parse_chart_json};
use aao_judge::{ActiveTouchTracker, TouchEvent, TouchPhase};
use aao_render::{
    BandBuilderScratch, FieldMetrics, FrameTelemetry, RenderConfig, SafeInsetsPx, SceneFrame,
    TextureDimensions, TextureSlot, VisualPackBundle, build_slide_band_vertices,
    render_offscreen_rgba8, strip_srgb_format,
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
