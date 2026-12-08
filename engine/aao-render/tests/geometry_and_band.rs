use std::path::PathBuf;

use aao_chart::{
    CompileOptions, TimeScaleKeyframe, TimeScaleTimeline, compile_chart, parse_chart_json,
};
use aao_render::{
    BandBuilderScratch, BandPoint, FieldMetrics, RenderConfig, approach_a, approach_seconds,
    build_slide_band_vertices, split_band_at_folds,
};

#[test]
fn phone_20_9_and_tablet_4_3_and_3_2_fit_all_seven_lanes_and_field_within_viewport() {
    let cfg = RenderConfig::default();

    let phone = FieldMetrics::compute(2400, 1080, cfg);
    let (pl, pr) = phone.track_bounds_at_judgement();
    assert!(pl > 0.0 && pr < 2400.0, "phone track overflow: {pl}..{pr}");
    assert!((phone.lane_height - 0.82 * 1080.0).abs() < 1e-3);
    assert!((phone.scale_x - 1080.0 / 750.0).abs() < 1e-5);

    let ipad = FieldMetrics::compute(2048, 1536, cfg);
    let (tl, tr) = ipad.track_bounds_at_judgement();
    let field = ipad.field_image_rect();
    assert!(tl > 0.0 && tr < 2048.0, "4:3 tablet track overflow: {tl}..{tr}");
    assert!(field.x >= 0.0 && field.right() <= 2048.0, "4:3 field overflow: {field:?}");
    assert!((ipad.lane_height - 0.82 * 1536.0).abs() < 1e-3);
    assert!((ipad.scale_x - 2048.0 / 1334.0).abs() < 1e-5);

    let tab32 = FieldMetrics::compute(2160, 1440, cfg);
    let (l32, r32) = tab32.track_bounds_at_judgement();
    assert!(l32 > 0.0 && r32 < 2160.0);
    assert!((tab32.lane_height - 0.82 * 1440.0).abs() < 1e-3);

    let phone_bg = phone.background_cover_rect(2048, 1024);
    assert!(phone_bg.x <= 0.0 && phone_bg.right() >= 2400.0);
    assert!(phone_bg.y <= 0.0 && phone_bg.bottom() >= 1080.0);

    let ipad_bg = ipad.background_cover_rect(2048, 1024);
    assert!(ipad_bg.x <= 0.0 && ipad_bg.right() >= 2048.0);
    assert!(ipad_bg.y <= 0.0 && ipad_bg.bottom() >= 1536.0);
}

#[test]
fn dynamic_params_and_mirror_and_collinearity_hold() {
    let base = FieldMetrics::compute(2400, 1080, RenderConfig::default());
    let wide = FieldMetrics::compute(
        2400,
        1080,
        RenderConfig {
            lane_width_scale: 1.2,
            judgement_line_y_offset: 0.05,
            note_size: 1.3,
            mirror: true,
            ..RenderConfig::default()
        },
    );

    assert!((wide.lane_width - base.lane_width * 1.2).abs() < 1e-3);
    assert!((wide.lane_height - 0.87 * 1080.0).abs() < 1e-3);
    assert!((wide.note_width(1.0) - base.note_width(1.0) * 1.2 * 1.3).abs() < 1e-2);

    let x0_normal = base.lane_center_x(0.0, 1.0);
    let x6_normal = base.lane_center_x(6.0, 1.0);
    let mirrored = FieldMetrics::compute(
        2400,
        1080,
        RenderConfig {
            mirror: true,
            ..RenderConfig::default()
        },
    );
    assert!((mirrored.lane_center_x(0.0, 1.0) - x6_normal).abs() < 1e-3);
    assert!((mirrored.lane_center_x(6.0, 1.0) - x0_normal).abs() < 1e-3);

    let ipad = FieldMetrics::compute(2048, 1536, RenderConfig::default());
    let slope_mid = (ipad.lane_center_x(1.0, 0.5) - ipad.center_x) / ipad.field_y(0.5);
    let slope_end = (ipad.lane_center_x(1.0, 1.0) - ipad.center_x) / ipad.field_y(1.0);
    assert!((slope_mid - slope_end).abs() < 1e-5);
}

#[test]
fn sonolus_piecewise_approach_and_time_scale_visual_distance() {
    assert!((approach_seconds(1.0) - 5.5).abs() < 1e-9);
    assert!((approach_seconds(10.0) - 1.0).abs() < 1e-9);
    assert!((approach_seconds(11.0) - 0.5).abs() < 1e-9);
    assert!((approach_seconds(11.5) - 0.45).abs() < 1e-9);
    assert!((approach_seconds(12.0) - 0.4).abs() < 1e-9);
    assert!((approach_seconds(15.5) - 0.1).abs() < 1e-9);

    let t = approach_seconds(10.0);
    assert!((approach_a(0.0, t) - 1.0).abs() < 1e-9);
    assert!(approach_a(-t, t) > 0.05 && approach_a(-t, t) < 0.065);

    let ts = TimeScaleTimeline::from_keyframes(&[
        TimeScaleKeyframe { time: 0.0, speed: 1.0 },
        TimeScaleKeyframe { time: 1.0, speed: 2.0 },
    ]);
    let v_now = ts.visual_distance_at(1.0);
    let v_note = ts.visual_distance_at(1.5);
    assert!((v_note - v_now - 1.0).abs() < 1e-9);
    assert!((approach_a(v_now - v_note, 1.0) - approach_a(-1.0, 1.0)).abs() < 1e-9);
}

#[test]
fn split_band_at_folds_splits_reversals_and_preserves_horizontal_hops() {
    let pts = vec![
        BandPoint { x: 100.0, y: 100.0, half: 20.0 },
        BandPoint { x: 120.0, y: 200.0, half: 25.0 },
        BandPoint { x: 180.0, y: 200.0, half: 25.0 },
        BandPoint { x: 150.0, y: 140.0, half: 22.0 },
        BandPoint { x: 170.0, y: 260.0, half: 30.0 },
    ];
    let mut runs = Vec::new();
    split_band_at_folds(&pts, &mut runs);
    assert_eq!(runs.len(), 3, "expected 3 monotonic runs, got {runs:?}");
    assert_eq!(runs[0], (0, 3));
    assert_eq!(runs[1], (2, 4));
    assert_eq!(runs[2], (3, 5));
}

#[test]
fn stress_chart_150030_generates_valid_band_vertices_if_present() {
    let chart_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local-assets/test-media/charts/150030.json");
    if !chart_path.exists() {
        if std::env::var("AAO_REQUIRE_REAL_MEDIA").as_deref() == Ok("1") {
            panic!("Missing stress chart 150030 at {}", chart_path.display());
        }
        return;
    }
    let raw = std::fs::read_to_string(&chart_path).expect("read 150030.json");
    let parsed = parse_chart_json(&raw).expect("parse 150030.json");
    let compiled = compile_chart(&parsed, CompileOptions::default());
    assert!(compiled.notes.len() > 1000);
    assert!(compiled.slides.len() > 100);

    let cfg = RenderConfig::default();
    let metrics = FieldMetrics::compute(2400, 1080, cfg);
    let mut scratch = BandBuilderScratch::with_capacity();
    let mut verts = Vec::with_capacity(4096);

    let mut total_verts = 0usize;
    let mut t = 0.0;
    while t < compiled.end_seconds {
        let v = compiled.time_scale_timeline.visual_distance_at(t);
        build_slide_band_vertices(&compiled, &metrics, cfg, t, v, &mut scratch, &mut verts);
        assert_eq!(verts.len() % 6, 0);
        for vtx in &verts {
            assert!(vtx.position[0].is_finite() && vtx.position[1].is_finite());
            assert!(vtx.profile[0].is_finite() && vtx.profile[1].is_finite());
        }
        total_verts += verts.len();
        t += 0.5;
    }
    assert!(total_verts > 0, "expected slide band vertices across 150030");
}

#[test]
fn approaching_slide_bands_in_upper_75_percent_of_window_are_not_culled() {
    let raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":2,"lane":2},
            {"beat":4,"lane":4}
        ]}
    ]"#;
    let parsed = parse_chart_json(raw).expect("parse simple slide");
    let compiled = compile_chart(&parsed, CompileOptions::default());
    let cfg = RenderConfig { note_speed: 10.0, ..RenderConfig::default() };
    let metrics = FieldMetrics::compute(2400, 1080, cfg);
    let mut scratch = BandBuilderScratch::with_capacity();
    let mut verts = Vec::with_capacity(256);
    build_slide_band_vertices(&compiled, &metrics, cfg, 0.2, 0.2, &mut scratch, &mut verts);
    assert!(!verts.is_empty(), "approaching slide 0.8s ahead was erroneously culled!");
}
