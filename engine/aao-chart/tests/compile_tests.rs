use aao_chart::{
    CompileOptions, CompiledNoteKind, Direction, KeySoundDedupMode, KeySoundKind, KeySoundSpec,
    RuleProfile, SlideNodeRole, TimeScaleKeyframe, TimeScaleTimeline, compile_chart,
    compile_chart_with_time_scale, directional_covered_lanes, parse_chart_json,
};

fn assert_close(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual} (diff = {})",
        (actual - expected).abs()
    );
}

#[test]
fn compiles_standard_notes_in_playback_time_order_and_ignores_system() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "System", "beat": 0, "data": "bgm.wav" },
        { "type": "Single", "beat": 4, "lane": 3 },
        { "type": "Single", "beat": 2, "lane": 0, "flick": true },
        { "type": "Single", "beat": 1, "lane": 6, "skill": true },
        { "type": "Directional", "beat": 3, "lane": 2, "direction": "Right", "width": 3 },
        { "type": "Directional", "beat": 5, "lane": 1, "direction": "Other", "width": 5 }
    ]"#;

    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    assert_eq!(compiled.playable_note_count, 5);
    assert_eq!(compiled.pre_origin_skipped_count, 0);
    assert_eq!(compiled.notes.len(), 5);

    let times: Vec<f64> = compiled.notes.iter().map(|n| n.real_seconds).collect();
    assert_eq!(times, vec![0.5, 1.0, 1.5, 2.0, 2.5]);
    // Default constant 1.0x time scale -> visual_distance == real_seconds
    for n in &compiled.notes {
        assert_eq!(n.visual_distance, n.real_seconds);
    }

    assert_eq!(
        compiled.notes[0].key_sound,
        KeySoundSpec { kind: KeySoundKind::Skill, tier: 0 }
    );
    assert_eq!(
        compiled.notes[1].key_sound,
        KeySoundSpec { kind: KeySoundKind::Flick, tier: 0 }
    );
    assert_eq!(
        compiled.notes[2].key_sound,
        KeySoundSpec { kind: KeySoundKind::Directional, tier: 3 }
    );
    assert_eq!(
        compiled.notes[3].key_sound,
        KeySoundSpec { kind: KeySoundKind::Tap, tier: 0 }
    );
    // width=5 clamps to tier 3; non-"Left" direction falls back to Right
    assert_eq!(
        compiled.notes[4].key_sound,
        KeySoundSpec { kind: KeySoundKind::Directional, tier: 3 }
    );
    assert_eq!(
        compiled.notes[4].kind,
        CompiledNoteKind::Directional {
            direction: Direction::Right,
            width: 5.0,
        }
    );

    // Covered lanes helper: lane=2 Right width=3 -> [2, 3, 4]
    let lanes: Vec<f64> = directional_covered_lanes(2.0, Direction::Right, 3.0).collect();
    assert_eq!(lanes, vec![2.0, 3.0, 4.0]);
}

#[test]
fn handles_slide_projection_sp_contagion_degeneration_and_endpoint_flags() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 0, "lane": 0, "hidden": true },
                { "beat": 1, "lane": 1, "hidden": true }
            ]
        },
        {
            "type": "Long",
            "connections": [
                { "beat": 0, "lane": 0, "hidden": true },
                { "beat": 2, "lane": 3, "flick": true },
                { "beat": 3, "lane": 5, "hidden": true }
            ]
        },
        {
            "type": "Slide",
            "connections": [
                { "beat": 4, "lane": 0, "hidden": true },
                { "beat": 6, "lane": 4, "flick": true, "skill": true },
                { "beat": 5, "lane": 2, "flick": true, "skill": true },
                { "beat": 4.5, "lane": 1, "flick": true, "skill": true }
            ]
        },
        {
            "type": "Slide",
            "connections": [
                { "beat": 10, "lane": 1 },
                { "beat": 11, "lane": 3, "hidden": true },
                { "beat": 12, "lane": 5 },
                { "beat": 13, "lane": 6 }
            ]
        }
    ]"#;

    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    // Slide 0 (all hidden) -> 0 notes, 0 bands, silently ignored
    // Slide 1 (1 visible after trimming leading/trailing hidden) -> SingleEndpoint with flick active
    // Slide 2 (unsorted + leading hidden -> SP contagious even after trimming leading hidden!):
    //   projected: beat 4.5 (Start: flick ignored, skill active),
    //              beat 5.0 (Tick: flick ignored, skill ignored),
    //              beat 6.0 (End: flick active, skill active -> key sound Flick)
    // Slide 3 (4 points, 1 internal hidden):
    //   projected: beat 10 (Start), beat 11 (hidden), beat 12 (Tick), beat 13 (End)
    //   span 0: 10..12 -> lead is Start (endpoint) -> hold_among = false for both sub-bands (10-11, 11-12)
    //   span 1: 12..13 -> lead is Tick (non-endpoint) -> hold_among = true for band (12-13)
    assert_eq!(compiled.playable_note_count, 1 + 3 + 3);
    assert_eq!(compiled.slides.len(), 3); // all-hidden slide omitted

    // Check degenerate 1-point slide (beat 2 -> t=1.0)
    let deg = &compiled.notes[0];
    assert_close(deg.real_seconds, 1.0, 1e-12);
    assert_eq!(
        deg.kind,
        CompiledNoteKind::SlideNode {
            slide_index: 0,
            role: SlideNodeRole::SingleEndpoint,
            flick: true,
            skill: false,
        }
    );
    assert_eq!(deg.key_sound.kind, KeySoundKind::Flick);
    assert!(compiled.slides[0].sp); // had leading/trailing hidden in raw connections

    // Check non-monotonic slide with leading hidden -> SP contagious!
    assert!(compiled.slides[1].sp);
    let s1_start = &compiled.notes[1]; // beat 4.5 -> 2.25s
    let s1_tick = &compiled.notes[2]; // beat 5.0 -> 2.5s
    let s1_end = &compiled.notes[3]; // beat 6.0 -> 3.0s
    assert_eq!(
        s1_start.kind,
        CompiledNoteKind::SlideNode {
            slide_index: 1,
            role: SlideNodeRole::Start,
            flick: false, // suppressed on start
            skill: true,
        }
    );
    assert_eq!(s1_start.key_sound.kind, KeySoundKind::Skill);
    assert_eq!(
        s1_tick.kind,
        CompiledNoteKind::SlideNode {
            slide_index: 1,
            role: SlideNodeRole::Tick,
            flick: false, // suppressed on middle tick
            skill: false, // suppressed on middle tick
        }
    );
    assert_eq!(s1_tick.key_sound.kind, KeySoundKind::Slide);
    assert_eq!(
        s1_end.kind,
        CompiledNoteKind::SlideNode {
            slide_index: 1,
            role: SlideNodeRole::End,
            flick: true,
            skill: true,
        }
    );
    assert_eq!(s1_end.key_sound.kind, KeySoundKind::Flick);

    // Check Slide 3 (slide_index = 2): SP bands, hold_among, and continuous lane interpolation
    assert!(compiled.slides[2].sp);
    let s2_bands = compiled.slide_bands(2);
    assert_eq!(s2_bands.len(), 3);
    assert!(!s2_bands[0].hold_among); // 10->11 inside span 10..12
    assert!(!s2_bands[1].hold_among); // 11->12 inside span 10..12
    assert!(s2_bands[2].hold_among); // 12->13 inside span 12..13

    // Lane interpolation across hidden waypoint: beat 10(5.0s, lane 1) -> beat 11(5.5s, lane 3) -> beat 12(6.0s, lane 5)
    assert_close(compiled.slide_lane_at_time(2, 5.25).unwrap(), 2.0, 1e-12);
    assert_close(compiled.slide_lane_at_time(2, 5.75).unwrap(), 4.0, 1e-12);
    assert_close(compiled.slide_lane_at_time(2, 6.25).unwrap(), 5.5, 1e-12);
    assert_eq!(compiled.slide_lane_at_time(2, 4.9), None);
}

#[test]
fn preserves_same_beat_connection_array_order_in_slide_projection() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 2, "lane": 5 },
                { "beat": 2, "lane": 1 },
                { "beat": 2, "lane": 4 }
            ]
        }
    ]"#;
    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());
    assert_eq!(compiled.bands.len(), 2);
    assert_eq!((compiled.bands[0].lane0, compiled.bands[0].lane1), (5.0, 1.0));
    assert_eq!((compiled.bands[1].lane0, compiled.bands[1].lane1), (1.0, 4.0));
    // Zero-duration segment does not divide by zero
    assert_eq!(compiled.bands[0].lane_at_time(1.0), 5.0);
}

#[test]
fn skips_pre_origin_hittables_while_keeping_negative_beat_non_negative_time_and_origin_crossing_bands() {
    // First BPM at beat -4 (120 BPM):
    // beat -6 -> t = -1.0s (pre-origin -> skipped)
    // beat -4 -> t = 0.0s (normal!)
    // beat -2 -> t = 1.0s (negative beat, t >= 0 -> normal!)
    let json = r#"[
        { "type": "BPM", "beat": -4, "bpm": 120 },
        { "type": "Single", "beat": -6, "lane": 0 },
        { "type": "Single", "beat": -2, "lane": 3 },
        {
            "type": "Slide",
            "connections": [
                { "beat": -6, "lane": 1 },
                { "beat": -2, "lane": 5 }
            ]
        },
        {
            "type": "Slide",
            "connections": [
                { "beat": -8, "lane": 0 },
                { "beat": -5, "lane": 2 }
            ]
        }
    ]"#;

    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    // Pre-origin skipped: Single(-6), Slide1-start(-6), Slide2-start(-8), Slide2-end(-5) => 4 skipped
    assert_eq!(compiled.pre_origin_skipped_count, 4);
    // Playable: Single(-2) + Slide1-end(-2) => 2 playable
    assert_eq!(compiled.playable_note_count, 2);
    assert_eq!(compiled.notes.len(), 2);
    assert!(compiled.notes.iter().all(|n| n.real_seconds >= 0.0));

    // Origin-crossing band (-1.0s -> 1.0s) is retained; fully negative band (-2.0s -> -0.5s) is dropped
    assert_eq!(compiled.bands.len(), 1);
    assert_close(compiled.bands[0].t0, -1.0, 1e-12);
    assert_close(compiled.bands[0].t1, 1.0, 1e-12);
    assert_close(compiled.bands[0].lane_at_time(0.0), 3.0, 1e-12);

    // Pre-origin notes do not enter auto_key_sound_events
    assert!(compiled.auto_key_sound_events.iter().all(|e| e.real_seconds >= 0.0));
}

#[test]
fn mirrors_lanes_and_directional_sides_including_out_of_range_lanes() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 1, "lane": 1 },
        { "type": "Single", "beat": 1, "lane": -1 },
        { "type": "Directional", "beat": 2, "lane": 2, "direction": "Right", "width": 3 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 3, "lane": 0 },
                { "beat": 4, "lane": 5 }
            ]
        }
    ]"#;

    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(
        &parsed,
        CompileOptions {
            rule_profile: RuleProfile::BestdoriStandard,
            mirror: true,
            key_sound_dedup: KeySoundDedupMode::MergedTapSlide,
        },
    );

    // Single lane 1 -> 5; out-of-range lane -1 -> 7
    assert_eq!(compiled.notes[0].lane, 5.0);
    assert_eq!(compiled.notes[1].lane, 7.0);

    // Directional lane 2 Right width 3 -> mirrored lane 4 Left width 3 -> same covered lane set {2, 3, 4}
    assert_eq!(compiled.notes[2].lane, 4.0);
    assert_eq!(
        compiled.notes[2].kind,
        CompiledNoteKind::Directional {
            direction: Direction::Left,
            width: 3.0,
        }
    );
    let mut covered: Vec<f64> = directional_covered_lanes(4.0, Direction::Left, 3.0).collect();
    covered.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(covered, vec![2.0, 3.0, 4.0]);

    // Slide band lanes mirrored: 0->6, 5->1
    assert_eq!((compiled.bands[0].lane0, compiled.bands[0].lane1), (6.0, 1.0));
}

#[test]
fn groups_simultaneous_click_lines_for_endpoints_only() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 1, "lane": 5 },
        { "type": "Directional", "beat": 1, "lane": 1, "direction": "Left", "width": 2 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 1, "lane": 3 },
                { "beat": 2, "lane": 4 },
                { "beat": 3, "lane": 6 }
            ]
        },
        { "type": "Single", "beat": 2, "lane": 0 },
        { "type": "Single", "beat": 3, "lane": 2 }
    ]"#;

    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    // beat 1: Single(5) + Directional(1) + Slide Start(3) => 3 endpoints -> simultaneous line [1, 3, 5]
    // beat 2: Single(0) + Slide Tick(4) => Tick excluded -> only 1 endpoint -> NO simultaneous line!
    // beat 3: Slide End(6) + Single(2) => 2 endpoints -> simultaneous line [2, 6]
    assert_eq!(compiled.simultaneous_lines.len(), 2);
    assert_close(compiled.simultaneous_lines[0].real_seconds, 0.5, 1e-12);
    assert_eq!(compiled.simultaneous_lanes(&compiled.simultaneous_lines[0]), &[1.0, 3.0, 5.0]);
    assert_eq!(compiled.simultaneous_lines[0].min_lane, 1.0);
    assert_eq!(compiled.simultaneous_lines[0].max_lane, 5.0);

    assert_close(compiled.simultaneous_lines[1].real_seconds, 1.5, 1e-12);
    assert_eq!(compiled.simultaneous_lanes(&compiled.simultaneous_lines[1]), &[2.0, 6.0]);

    for line in &compiled.simultaneous_lines {
        let lanes = compiled.simultaneous_lanes(line);
        let idxs = compiled.simultaneous_note_indices(line);
        assert_eq!(lanes.len(), idxs.len());
        for (&lane, &nidx) in lanes.iter().zip(idxs.iter()) {
            assert_eq!(compiled.notes[nidx as usize].lane, lane);
            assert_close(compiled.notes[nidx as usize].real_seconds, line.real_seconds, 1e-12);
        }
    }
}

#[test]
fn preserves_band_array_order_and_indexes_time_and_visual_windows() {
    // Later-placed slide is earlier in time; also insert >64 bands to test multi-block indexing.
    let mut notes = vec![r#"{"type":"BPM","beat":0,"bpm":120}"#.to_string()];
    // Slide 0: late (beats 200..202 -> 100s..101s)
    notes.push(r#"{"type":"Slide","connections":[{"beat":200,"lane":0},{"beat":202,"lane":6}]}"#.to_string());
    // 70 middle slides (beats 20..90 -> 10s..45s)
    for i in 0..70 {
        let b0 = 20 + i;
        let b1 = b0 + 1;
        notes.push(format!(
            r#"{{"type":"Slide","connections":[{{"beat":{b0},"lane":1}},{{"beat":{b1},"lane":2}}]}}"#
        ));
    }
    // Last slide: early (beats 0..2 -> 0s..1s)
    notes.push(r#"{"type":"Slide","connections":[{"beat":0,"lane":6},{"beat":2,"lane":0}]}"#.to_string());

    let json = format!("[{}]", notes.join(","));
    let parsed = parse_chart_json(&json).unwrap();

    // Custom TimeScaleTimeline: 2.0x speed after t=5s
    let ts = TimeScaleTimeline::from_keyframes(&[TimeScaleKeyframe { time: 5.0, speed: 2.0 }]);
    let compiled = compile_chart_with_time_scale(&parsed, CompileOptions::default(), ts);

    assert_eq!(compiled.bands.len(), 72);
    assert_eq!(compiled.band_blocks.len(), 2); // 64 + 8

    // Array order preserved: slide 0 (100..101s) comes BEFORE slide 71 (0..1s)
    assert_eq!(compiled.bands[0].slide_index, 0);
    assert_eq!(compiled.bands[71].slide_index, 71);

    // Time window [0.2, 0.8] only hits block 1 (last slide)
    let hit_time: Vec<u32> = compiled
        .bands_in_time_window(0.2, 0.8)
        .map(|b| b.slide_index)
        .collect();
    assert_eq!(hit_time, vec![71]);

    // Visual window for Slide 0: t=100 -> v = 5 + 95*2 = 195; t=101 -> v = 197
    let hit_vis: Vec<u32> = compiled
        .bands_in_visual_window(195.5, 196.5)
        .map(|b| b.slide_index)
        .collect();
    assert_eq!(hit_vis, vec![0]);
}

#[test]
fn computes_backflow_hold_among_by_playback_order() {
    // ADR-0010 backflow: beat 0->0s, beat 4->2s, beat 8->0s
    // Slide across beats 5 (1.5s), 6 (1.0s), 7 (0.5s):
    //   Span 0 (5->6): playback encounters beat 6 (Tick, 1.0s) BEFORE beat 5 (Start, 1.5s) -> lead is Tick -> hold_among = true!
    //   Span 1 (6->7): playback encounters beat 7 (End, 0.5s) BEFORE beat 6 (Tick, 1.0s) -> lead is End -> hold_among = false!
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "BPM", "beat": 4, "bpm": -120 },
        { "type": "BPM", "beat": 8, "bpm": 120 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 5, "lane": 1 },
                { "beat": 6, "lane": 3 },
                { "beat": 7, "lane": 5 }
            ]
        }
    ]"#;
    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    assert_eq!(compiled.bands.len(), 2);
    assert_close(compiled.bands[0].t0, 1.5, 1e-12);
    assert_close(compiled.bands[0].t1, 1.0, 1e-12);
    assert!(compiled.bands[0].hold_among);

    assert_close(compiled.bands[1].t0, 1.0, 1e-12);
    assert_close(compiled.bands[1].t1, 0.5, 1e-12);
    assert!(!compiled.bands[1].hold_among);

    // Notes sorted by playback time ascending: beat 7 (0.5s), beat 6 (1.0s), beat 5 (1.5s)
    let note_times: Vec<f64> = compiled.notes.iter().map(|n| n.real_seconds).collect();
    assert_eq!(note_times, vec![0.5, 1.0, 1.5]);
}

#[test]
fn deduplicates_auto_key_sound_events_and_normalizes_gain_in_both_modes() {
    // At beat 2 (t=1.0s):
    //   - Single tap
    //   - Slide start (slide)
    //   - Single flick
    //   - Directional width 2 (tier 2)
    //   - Another Single flick (duplicate)
    // At beat 4 (t=2.0s):
    //   - Slide end (slide) -> single event -> gain = 1.0
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 0 },
        { "type": "Single", "beat": 2, "lane": 1, "flick": true },
        { "type": "Single", "beat": 2, "lane": 2, "flick": true },
        { "type": "Directional", "beat": 2, "lane": 3, "direction": "Right", "width": 2 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 2, "lane": 6 },
                { "beat": 4, "lane": 6 }
            ]
        }
    ]"#;
    let parsed = parse_chart_json(json).unwrap();

    // Default MergedTapSlide: tap ≡ slide -> 3 distinct samples at t=1.0s (tap/slide, flick, dir-2) -> gain = 1/sqrt(3)
    let merged = compile_chart(&parsed, CompileOptions::default());
    let at_1s: Vec<_> = merged
        .auto_key_sound_events
        .iter()
        .filter(|e| e.real_seconds == 1.0)
        .collect();
    assert_eq!(at_1s.len(), 3);
    for e in &at_1s {
        assert_close(e.gain, 1.0 / 3.0_f64.sqrt(), 1e-12);
    }
    let at_2s: Vec<_> = merged
        .auto_key_sound_events
        .iter()
        .filter(|e| e.real_seconds == 2.0)
        .collect();
    assert_eq!(at_2s.len(), 1);
    assert_close(at_2s[0].gain, 1.0, 1e-12);

    // DistinctKindAndTier: tap and slide stay separate -> 4 distinct samples at t=1.0s -> gain = 1/sqrt(4) = 0.5
    let distinct = compile_chart(
        &parsed,
        CompileOptions {
            key_sound_dedup: KeySoundDedupMode::DistinctKindAndTier,
            ..CompileOptions::default()
        },
    );
    let at_1s_d: Vec<_> = distinct
        .auto_key_sound_events
        .iter()
        .filter(|e| e.real_seconds == 1.0)
        .collect();
    assert_eq!(at_1s_d.len(), 4);
    for e in &at_1s_d {
        assert_close(e.gain, 0.5, 1e-12);
    }
}

#[test]
fn rule_profiles_match_in_m0_and_compiled_chart_outlives_parsed_chart() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 150 },
        { "type": "Single", "beat": 1, "lane": 2, "customExt": "ignored-in-m0" },
        { "type": "Directional", "beat": 2, "lane": 4, "direction": "Left", "width": 2 },
        { "type": "Slide", "connections": [{ "beat": 3, "lane": 0 }, { "beat": 4, "lane": 6, "flick": true }] }
    ]"#;

    let (compiled_aao, compiled_std) = {
        let parsed = parse_chart_json(json).unwrap();
        let aao = compile_chart(
            &parsed,
            CompileOptions {
                rule_profile: RuleProfile::Aao,
                ..CompileOptions::default()
            },
        );
        let std = compile_chart(
            &parsed,
            CompileOptions {
                rule_profile: RuleProfile::BestdoriStandard,
                ..CompileOptions::default()
            },
        );
        // `parsed` is dropped at the end of this block.
        (aao, std)
    };

    assert_eq!(compiled_aao.notes, compiled_std.notes);
    assert_eq!(compiled_aao.slides, compiled_std.slides);
    assert_eq!(compiled_aao.bands, compiled_std.bands);
    assert_eq!(compiled_aao.simultaneous_lines, compiled_std.simultaneous_lines);
    assert_eq!(compiled_aao.auto_key_sound_events, compiled_std.auto_key_sound_events);
    assert_eq!(compiled_aao.end_seconds, compiled_std.end_seconds);
}

#[test]
fn slide_lanes_at_time_reports_all_folds_in_backflow_and_end_seconds_takes_max_time() {
    // ADR-0010 Appendix B: t(0)=0, t(5)=2.5, t(6.5)=1.75, t(8)=2.5
    // A slide from beat 3 (1.5s, lane 0) -> beat 5 (2.5s, lane 2) -> beat 6.5 (1.75s, lane 4) -> beat 8 (2.5s, lane 6)
    // crosses t = 2.0s three times!
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "BPM", "beat": 5, "bpm": -120 },
        { "type": "BPM", "beat": 6.5, "bpm": 120 },
        {
            "type": "Slide",
            "connections": [
                { "beat": 3, "lane": 0 },
                { "beat": 5, "lane": 2 },
                { "beat": 6.5, "lane": 4 },
                { "beat": 7, "lane": 6 }
            ]
        }
    ]"#;
    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    // beat 7 is at t = 2.0s, while beat 5 is at t = 2.5s -> end_seconds must be 2.5s (not 2.0s!)
    assert_close(compiled.end_seconds, 2.5, 1e-12);

    // At t = 2.0s:
    //   band 0 (1.5s..2.5s, lane 0..2) -> lane 1.0
    //   band 1 (2.5s..1.75s, lane 2..4) -> frac = (2.0 - 2.5) / (1.75 - 2.5) = 2/3 -> lane 2 + 4/3 = 10/3
    //   band 2 (1.75s..2.0s, lane 4..6) -> lane 6.0
    let lanes: Vec<f64> = compiled.slide_lanes_at_time(0, 2.0).collect();
    assert_eq!(lanes.len(), 3);
    assert_close(lanes[0], 1.0, 1e-12);
    assert_close(lanes[1], 2.0 + 4.0 / 3.0, 1e-12);
    assert_close(lanes[2], 6.0, 1e-12);
}

#[test]
fn classifies_straight_long_requiring_two_visible_nodes_and_all_projected_segments_same_lane() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": 1, "lane": 2 },
            { "beat": 3, "lane": 2 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 4, "lane": 2 },
            { "beat": 6, "lane": 4 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 7, "lane": 2 },
            { "beat": 8, "lane": 2 },
            { "beat": 9, "lane": 2 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 10, "lane": 2 },
            { "beat": 11, "lane": 4, "hidden": true },
            { "beat": 12, "lane": 2 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 13, "lane": 2 },
            { "beat": 14, "lane": 2, "hidden": true },
            { "beat": 15, "lane": 2 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 16, "lane": 2 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 17, "lane": 5, "hidden": true },
            { "beat": 18, "lane": 2 },
            { "beat": 20, "lane": 2 },
            { "beat": 21, "lane": 0, "hidden": true }
        ]}
    ]"#;
    let parsed = parse_chart_json(json).unwrap();
    let compiled = compile_chart(&parsed, CompileOptions::default());

    assert_eq!(compiled.slides.len(), 7);
    assert!(compiled.slides[0].is_straight_long, "2-pt vertical long");
    assert!(!compiled.slides[1].is_straight_long, "2-pt slanted slide");
    assert!(!compiled.slides[2].is_straight_long, "3-pt vertical slide with Tick");
    assert!(
        !compiled.slides[3].is_straight_long,
        "SP slide with hidden bend must NOT be classified as straight long"
    );
    assert!(compiled.slides[3].sp);
    assert!(compiled.slides[4].is_straight_long, "SP slide with collinear hidden point");
    assert!(compiled.slides[4].sp);
    assert!(!compiled.slides[5].is_straight_long, "degenerate 1-pt slide");
    assert!(
        compiled.slides[6].is_straight_long,
        "trimmed leading/trailing hidden points do not disqualify straight core"
    );
    assert!(compiled.slides[6].sp);
}
