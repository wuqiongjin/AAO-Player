use std::path::PathBuf;

use aao_chart::{
    CompileOptions, TimeScaleKeyframe, TimeScaleTimeline, compile_chart, parse_chart_json,
};
use aao_render::{
    BandBuilderScratch, BandPoint, BandVertex, FieldMetrics, HudLayout, RenderConfig, SafeInsetsPx, StageTier,
    approach_a, approach_seconds, build_slide_band_vertices, build_slide_band_vertices_filtered, split_band_at_folds,
};

/// Calibrated official layout (see `docs/research/official-stage-geometry.md` §1):
/// tablet `0.758 H / 11.56% W`, phone `0.777 H / 8.72% W`, split at `W / H = 1.75`.
#[test]
fn calibrated_tiers_place_judgement_line_and_lane_width() {
    let cfg = RenderConfig::default();

    // iPad Pro 11" native: measured line 0.7578 H, lane 276.1 px (11.56% W).
    let ipad11 = FieldMetrics::compute(2388, 1668, cfg);
    assert_eq!(ipad11.tier, StageTier::Tablet);
    assert!((ipad11.lane_height / 1668.0 - 0.758).abs() < 1e-5);
    // Measured 1263.9 native px; the model lands within 1 px.
    assert!((ipad11.lane_height - 1264.34).abs() < 0.5);
    assert!((ipad11.lane_width / 2388.0 - 0.1156).abs() < 1e-3);

    // 4:3 tablet: same tier, same ratios.
    let ipad43 = FieldMetrics::compute(2048, 1536, cfg);
    assert_eq!(ipad43.tier, StageTier::Tablet);
    assert!((ipad43.lane_height - 0.758 * 1536.0).abs() < 1e-3);
    assert!((ipad43.lane_width / 2048.0 - 0.1156).abs() < 1e-3);

    // 3:2 tablet.
    let tab32 = FieldMetrics::compute(2160, 1440, cfg);
    assert_eq!(tab32.tier, StageTier::Tablet);
    assert!((tab32.lane_height - 0.758 * 1440.0).abs() < 1e-3);

    // 20:9 phone: measured 0.777 H / 8.72% W.
    let phone = FieldMetrics::compute(2400, 1080, cfg);
    assert_eq!(phone.tier, StageTier::Phone);
    assert!((phone.lane_height - 0.777 * 1080.0).abs() < 1e-3);
    assert!((phone.lane_width / 2400.0 - 0.0872).abs() < 1e-3);

    // 19.5:9 phone (iPhone 14 Pro native): measured 0.7698 H / 8.61% W.
    let iphone = FieldMetrics::compute(2556, 1179, cfg);
    assert_eq!(iphone.tier, StageTier::Phone);
    assert!((iphone.lane_height / 1179.0 - 0.777).abs() < 1e-3);
    assert!((iphone.lane_width / 2556.0 - 0.0872).abs() < 1e-3);

    // Tier boundary is hard: 1.74 -> tablet, 1.76 -> phone.
    assert_eq!(FieldMetrics::compute(1740, 1000, cfg).tier, StageTier::Tablet);
    assert_eq!(FieldMetrics::compute(1760, 1000, cfg).tier, StageTier::Phone);
}

#[test]
fn tracks_and_field_stay_inside_viewport_on_phone_and_tablet() {
    let cfg = RenderConfig::default();

    for (w, h) in [(2400u32, 1080u32), (2556, 1179), (2048, 1536), (2160, 1440), (2388, 1668)] {
        let m = FieldMetrics::compute(w, h, cfg);
        let (l, r) = m.track_bounds_at_judgement();
        assert!(l > 0.0 && r < w as f32, "{w}x{h} track overflow: {l}..{r}");
        let field = m.field_image_rect();
        assert!(
            field.x >= -1.0 && field.right() <= w as f32 + 1.0,
            "{w}x{h} field overflow: {field:?}"
        );
        assert!(field.y.abs() < 1e-3, "{w}x{h} field apex off the vanishing point: {field:?}");
        assert!(
            (field.bottom() - m.lane_height).abs() < 1e-3,
            "{w}x{h} field bottom off the judgement line: {field:?}"
        );
        let line = m.play_line_rect();
        assert!(line.w > 0.0 && line.h > 0.0, "{w}x{h} play line degenerate: {line:?}");

        let bg = m.background_cover_rect(2048, 1024);
        assert!(bg.x <= 0.0 && bg.right() >= w as f32, "{w}x{h} bg uncovered horizontally");
        assert!(bg.y <= 0.0 && bg.bottom() >= h as f32, "{w}x{h} bg uncovered vertically");
    }
}

/// The field image has the 7-lane dividers baked in: they run from the texture's top-edge center
/// (`580, 0`, i.e. the note vanishing point) down to `x = 41 + 154 * (i + 1)` at its bottom edge.
/// The rect must therefore keep that apex on `(center_x, 0)` and pin its bottom to the judgement
/// line; scaling by the native `1160 x 610` aspect drops the apex below `y = 0` and every divider
/// drifts off the note path at intermediate approach factors.
#[test]
fn field_image_dividers_stay_collinear_with_note_paths() {
    let cfg = RenderConfig::default();
    for m in [
        FieldMetrics::compute(2388, 1668, cfg), // iPad Pro 11"
        FieldMetrics::compute(2048, 1536, cfg), // 4:3 tablet
        FieldMetrics::compute(2160, 1440, cfg), // 3:2 tablet
        FieldMetrics::compute(2400, 1080, cfg), // 20:9 phone
        FieldMetrics::compute(2556, 1179, cfg), // iPhone 14 Pro
    ] {
        let rect = m.field_image_rect();
        assert!(rect.y.abs() < 1e-3, "{:?} field apex must sit on the vanishing point", m.tier);
        assert!(
            (rect.bottom() - m.lane_height).abs() < 1e-3,
            "{:?} field bottom must pin to the judgement line",
            m.tier
        );
        // Width anchored to the `7 × 154` lane span of the baked texture.
        assert!(
            (rect.w / (7.0 * m.lane_width) - 1160.0 / 1078.0).abs() < 1e-4,
            "{:?} field/lane span mismatch: {}",
            m.tier,
            rect.w
        );

        let tex_to_screen = rect.w / 1160.0;
        for a in [0.05f32, 0.2, 0.5, 0.8, 1.0] {
            // Divider `i` sits between lanes `i` and `i + 1` for `i in 0..=5`.
            for boundary in 0..6usize {
                let tex_x_bottom = 41.0 + 154.0 * (boundary as f32 + 1.0);
                let tex_x = 580.0 + (tex_x_bottom - 580.0) * a;
                let image_x = rect.x + tex_x * tex_to_screen;
                let note_x = m.center_x + (boundary as f32 - 2.5) * m.lane_width * a;
                assert!(
                    (image_x - note_x).abs() < 0.5,
                    "{:?} a={a} divider {boundary}: image {image_x} vs note {note_x}",
                    m.tier
                );
            }
        }
    }
}

/// Play line height follows its own texture aspect (official skins range 18–186 px tall).
#[test]
fn play_line_height_follows_texture_aspect() {
    let ipad = FieldMetrics::compute(2388, 1668, RenderConfig::default());
    let tall = ipad.play_line_rect_for(1800, 186);
    let short = ipad.play_line_rect_for(1800, 18);
    assert!((tall.h / short.h - 186.0 / 18.0).abs() < 1e-2);
    assert!((tall.w - short.w).abs() < 1e-3);
}

/// Slider extremes must keep the field image glued to the lane span, the note vanishing point and
/// the judgement line; the image may run past the viewport's left/right edges when lanes widen.
#[test]
fn slider_extremes_keep_field_glued_to_lanes_and_line() {
    let cfg = RenderConfig::default();
    for (w, h) in [(2400u32, 1080u32), (2048, 1536), (2160, 1440), (2388, 1668)] {
        for line_y in [0.65f32, 0.90] {
            for lw in [0.85f32, 1.25] {
                let m = FieldMetrics::compute(
                    w,
                    h,
                    RenderConfig {
                        judgement_line_y: Some(line_y),
                        lane_width_scale: lw,
                        ..cfg
                    },
                );
                let f = m.field_image_rect();
                assert!(
                    (f.w / (7.0 * m.lane_width) - 1160.0 / 1078.0).abs() < 1e-4,
                    "{w}x{h} L{line_y} W{lw} field/lane span desync"
                );
                assert!((f.bottom() - m.lane_height).abs() < 1e-3);
                assert!(f.y.abs() < 1e-3, "{w}x{h} L{line_y} W{lw} field apex off the vanishing point");
                assert!((f.h - m.lane_height).abs() < 1e-3);
                assert!(
                    (f.x + f.w * 0.5 - m.center_x).abs() < 1e-3,
                    "{w}x{h} L{line_y} W{lw} field not centered"
                );
            }
        }
    }
}

#[test]
fn dynamic_params_and_mirror_and_collinearity_hold() {
    let base = FieldMetrics::compute(2400, 1080, RenderConfig::default());
    let wide = FieldMetrics::compute(
        2400,
        1080,
        RenderConfig {
            lane_width_scale: 1.2,
            judgement_line_y: Some(0.87),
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

/// The judgement-line override is absolute (`y / H`) and applies identically on both tiers;
/// out-of-range or non-finite values fall back instead of producing a broken stage.
#[test]
fn judgement_line_override_is_absolute_and_clamped() {
    let at = |w, h, y| FieldMetrics::compute(w, h, RenderConfig { judgement_line_y: y, ..Default::default() });

    let phone = at(2400, 1080, Some(0.70));
    let ipad = at(2048, 1536, Some(0.70));
    assert!((phone.lane_height / 1080.0 - 0.70).abs() < 1e-5);
    assert!((ipad.lane_height / 1536.0 - 0.70).abs() < 1e-5);

    assert!((at(2400, 1080, Some(0.99)).judgement_line_ratio - 0.90).abs() < 1e-5);
    assert!((at(2400, 1080, Some(0.10)).judgement_line_ratio - 0.65).abs() < 1e-5);
    assert!((at(2400, 1080, Some(f32::NAN)).judgement_line_ratio - 0.777).abs() < 1e-5);
    assert!((at(2400, 1080, None).judgement_line_ratio - 0.777).abs() < 1e-5);

    let wide = FieldMetrics::compute(
        2400,
        1080,
        RenderConfig { lane_width_scale: 3.0, ..Default::default() },
    );
    assert!((wide.lane_width_scale - 1.25).abs() < 1e-6);
    let narrow = FieldMetrics::compute(
        2400,
        1080,
        RenderConfig { lane_width_scale: 0.1, ..Default::default() },
    );
    assert!((narrow.lane_width_scale - 0.85).abs() < 1e-6);
}

/// Rendering and touch hit-testing share one `lane_width`, so the tunable lane width can never
/// desync the drawn lanes from the lanes a finger actually hits.
#[test]
fn lane_width_scale_keeps_touch_mapping_in_sync() {
    let cfg = RenderConfig::default();
    let base = FieldMetrics::compute(2400, 1080, cfg);
    let wide = FieldMetrics::compute(
        2400,
        1080,
        RenderConfig { lane_width_scale: 1.25, ..cfg },
    );

    let x_outer = base.lane_center_x(6.0, 1.0);
    assert_eq!(base.visual_lane_at_x_px(x_outer), Some(6));
    assert_eq!(wide.visual_lane_at_x_px(x_outer), Some(5));

    // Outer boundary still resolves to the last lane on both.
    let (l, r) = wide.track_bounds_at_judgement();
    assert_eq!(wide.visual_lane_at_x_px(l + 1.0), Some(0));
    assert_eq!(wide.visual_lane_at_x_px(r - 1.0), Some(6));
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

#[test]
fn hud_layout_respects_safe_insets_and_keeps_within_tier_ratio_invariant() {
    let cfg = RenderConfig::default();
    let insets = SafeInsetsPx { left: 80.0, top: 32.0, right: 40.0, bottom: 24.0 };
    let assert_tier = |cases: &[(u32, u32)], expected_tier: StageTier, expected_ratio: f32| {
        let ratios: Vec<f32> = cases
            .iter()
            .map(|&(w, h)| {
                let m = FieldMetrics::compute(w, h, cfg);
                assert_eq!(m.tier, expected_tier);
                let hud = HudLayout::compute(&m, insets);
                let usable_w = (w as f32 - insets.left - insets.right).max(1.0);
                let ratio = hud.score_box.w / usable_w;
                assert!((ratio - expected_ratio).abs() < 1e-3, "unexpected {expected_tier:?} HUD ratio {ratio}");
                assert!(hud.top_y >= insets.top - 1e-4);
                assert!(hud.score_box.x >= insets.left - 1e-4);
                assert!(hud.pause_box.right() <= w as f32 - insets.right + 1e-4);
                assert!(hud.score_box.right() < hud.life_box.x);
                assert!(hud.life_box.right() < hud.pause_box.x);
                assert!(hud.score_band.x >= hud.score_box.x && hud.score_band.right() <= hud.score_box.right());
                assert!(hud.life_fill_max.x >= hud.life_box.x && hud.life_fill_max.right() <= hud.life_box.right());
                ratio
            })
            .collect();
        assert!(ratios.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-5));
    };

    assert_tier(&[(2400, 1080), (2556, 1179), (1920, 1080)], StageTier::Phone, 0.2565);
    assert_tier(&[(2160, 1440), (2048, 1536), (2388, 1668), (2732, 2048)], StageTier::Tablet, 0.3396);
}


#[test]
fn unheld_slide_bands_pass_past_judgement_line_while_held_bands_clip_at_line() {
    let raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":2,"lane":2},
            {"beat":6,"lane":4}
        ]}
    ]"#;
    let parsed = parse_chart_json(raw).expect("parse slide");
    let compiled = compile_chart(&parsed, CompileOptions::default());
    let cfg = RenderConfig { note_speed: 9.5, ..RenderConfig::default() };
    let metrics = FieldMetrics::compute(2412, 1080, cfg);
    let mut scratch = BandBuilderScratch::with_capacity();
    let mut verts: Vec<BandVertex> = Vec::with_capacity(256);

    // At t=1.10s (Start was at 1.00s), an unheld slide's band head (clip = NEG_INFINITY) crosses below lane_height.
    let hidden = [false];
    let unclipped = [f64::NEG_INFINITY];
    build_slide_band_vertices_filtered(
        &compiled,
        &metrics,
        cfg,
        1.10,
        1.10,
        Some(&hidden),
        Some(&unclipped),
        None,
        &mut scratch,
        &mut verts,
    );
    let max_y_unheld = verts.iter().map(|v| v.position[1]).fold(0.0f32, f32::max);
    assert!(
        max_y_unheld > metrics.lane_height + 50.0,
        "expected unheld band to cross below judgement line {}, got max_y={max_y_unheld}",
        metrics.lane_height
    );

    // While actively held at t=1.10s (clip = 1.10), the band head clips cleanly at the judgement line.
    let held_now = [1.10];
    build_slide_band_vertices_filtered(
        &compiled,
        &metrics,
        cfg,
        1.10,
        1.10,
        Some(&hidden),
        Some(&held_now),
        None,
        &mut scratch,
        &mut verts,
    );
    let max_y_held = verts.iter().map(|v| v.position[1]).fold(0.0f32, f32::max);
    assert!(
        max_y_held <= metrics.lane_height + 2.0,
        "expected held band to clip at judgement line {}, got max_y={max_y_held}",
        metrics.lane_height
    );
    assert!(max_y_held >= metrics.lane_height - 2.0);

    // If held up to 1.50s and released early, at t=1.55s only [1.50, 3.00] flows below judgement line:
    // the consumed [1.00, 1.50] prefix stays clipped (projected cutoff from t=1.50, not t=1.00).
    let lifted_at_150 = [1.50];
    build_slide_band_vertices_filtered(
        &compiled,
        &metrics,
        cfg,
        1.55,
        1.55,
        Some(&hidden),
        Some(&lifted_at_150),
        None,
        &mut scratch,
        &mut verts,
    );
    let max_y_lifted = verts.iter().map(|v| v.position[1]).fold(0.0f32, f32::max);
    assert!(
        max_y_lifted > metrics.lane_height && max_y_lifted < metrics.surface_h,
        "expected early-lifted band cutoff at t=1.50s to flow just below judgement line without reaching screen bottom, got {max_y_lifted}"
    );

    // Even after End (t=3.00s) has passed into the past window (t=3.05s), an unheld/missed band tail
    // continues cleanly past the judgement line instead of vanishing abruptly at t=3.00s.
    build_slide_band_vertices_filtered(
        &compiled,
        &metrics,
        cfg,
        3.05,
        3.05,
        Some(&hidden),
        Some(&unclipped),
        None,
        &mut scratch,
        &mut verts,
    );
    assert!(!verts.is_empty(), "expected unheld trailing band segment at t=3.05s to stay visible below line");
    let min_y_tail = verts.iter().map(|v| v.position[1]).fold(f32::INFINITY, f32::min);
    assert!(min_y_tail > metrics.lane_height);
}

#[test]
fn logical_span_hidden_bands_coexist_with_unheld_past_line_and_preserve_later_spans() {
    // Start(1.0) -> hidden(1.5) -> Tick1(2.0) -> End(3.0) => 3 SlideBands: [0,1] = [Start..Tick1], [2] = [Tick1..End]
    let raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":2,"lane":1},
            {"beat":3,"lane":2,"hidden":true},
            {"beat":4,"lane":3},
            {"beat":6,"lane":5}
        ]}
    ]"#;
    let compiled = compile_chart(&parse_chart_json(raw).expect("parse"), CompileOptions::default());
    assert_eq!(compiled.bands.len(), 3);
    let cfg = RenderConfig { note_speed: 6.0, ..RenderConfig::default() };
    let metrics = FieldMetrics::compute(2412, 1080, cfg);
    let mut scratch = BandBuilderScratch::with_capacity();
    let mut verts_alive: Vec<BandVertex> = Vec::with_capacity(256);
    let mut verts_first_span_missed: Vec<BandVertex> = Vec::with_capacity(256);

    let hidden_slides = [false];
    let unclipped = [f64::NEG_INFINITY];

    // Before Start MISS (t=1.10s, inside late window): all 3 bands alive, head crosses past judgement line.
    let no_hidden = [false, false, false];
    build_slide_band_vertices_filtered(
        &compiled,
        &metrics,
        cfg,
        1.10,
        1.10,
        Some(&hidden_slides),
        Some(&unclipped),
        Some(&no_hidden),
        &mut scratch,
        &mut verts_alive,
    );
    let max_y_alive = verts_alive.iter().map(|v| v.position[1]).fold(0.0f32, f32::max);
    assert!(
        max_y_alive > metrics.lane_height + 20.0,
        "unmissed unheld band must cross below judgement line, got max_y={max_y_alive}"
    );

    // Once Start MISSes (t=1.16s): logical span [Start..Tick1] (bands 0 & 1 including hidden sub-segment)
    // vanishes immediately, while [Tick1..End] (band 2, t in [2.0, 3.0]) stays rendered above the line!
    let first_span_hidden = [true, true, false];
    build_slide_band_vertices_filtered(
        &compiled,
        &metrics,
        cfg,
        1.16,
        1.16,
        Some(&hidden_slides),
        Some(&unclipped),
        Some(&first_span_hidden),
        &mut scratch,
        &mut verts_first_span_missed,
    );
    assert!(!verts_first_span_missed.is_empty(), "later live span [Tick1..End] must remain rendered");
    let max_y_remaining = verts_first_span_missed.iter().map(|v| v.position[1]).fold(0.0f32, f32::max);
    assert!(
        max_y_remaining < metrics.lane_height,
        "hidden [Start..Tick1] must disappear completely; remaining [Tick1..End] should be above line {}, got {max_y_remaining}",
        metrics.lane_height
    );
    assert!(verts_first_span_missed.len() < verts_alive.len());
}
