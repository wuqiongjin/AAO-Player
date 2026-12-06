use aao_chart::{BpmEvent, BpmTimeline, TimeScaleKeyframe, TimeScaleTimeline};

fn assert_close(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual} (diff = {})",
        (actual - expected).abs()
    );
}

#[test]
fn bpm_timeline_uses_first_effective_bpm_as_time_origin_and_extrapolates_before() {
    // First BPM at beat 30 (180 BPM), unsorted input, plus same-beat override at beat 30
    let tl = BpmTimeline::from_events(&[
        BpmEvent { beat: 60.0, bpm: 240.0 },
        BpmEvent { beat: 30.0, bpm: 120.0 },
        BpmEvent { beat: 30.0, bpm: 180.0 }, // later in array order -> wins at beat 30
    ]);

    assert_eq!(tl.origin_beat(), 30.0);
    assert_close(tl.beat_to_seconds(30.0), 0.0, 1e-12);
    assert_close(tl.beat_to_seconds(60.0), 10.0, 1e-12); // 30 beats @ 180 BPM = 10s
    assert_close(tl.beat_to_seconds(64.0), 11.0, 1e-12); // +4 beats @ 240 BPM = +1s
    // Before origin: extrapolates linearly with first effective BPM (180 BPM -> 1/3 s/beat)
    assert_close(tl.beat_to_seconds(0.0), -10.0, 1e-12);
    assert_close(tl.beat_to_seconds(27.0), -1.0, 1e-12);

    // Reverse lookup for negative seconds resolves on first effective segment
    let sols = tl.seconds_to_beat_solutions(-10.0);
    assert_eq!(sols.len(), 1);
    assert_close(sols[0].beat, 0.0, 1e-9);
}

#[test]
fn bpm_timeline_supports_negative_beat_origin() {
    let tl = BpmTimeline::from_events(&[BpmEvent { beat: -4.0, bpm: 120.0 }]);
    assert_eq!(tl.origin_beat(), -4.0);
    assert_close(tl.beat_to_seconds(-4.0), 0.0, 1e-12);
    assert_close(tl.beat_to_seconds(-2.0), 1.0, 1e-12);
    assert_close(tl.beat_to_seconds(0.0), 2.0, 1e-12);
    assert_close(tl.beat_to_seconds(-6.0), -1.0, 1e-12);
}

#[test]
fn bpm_timeline_handles_backflow_multi_solutions_and_max_beat_rule() {
    // ADR-0010 Appendix B minimal backflow chart:
    // t(0)=0, t(5)=2.5, t(6.5)=1.75, t(8)=2.5
    let tl = BpmTimeline::from_events(&[
        BpmEvent { beat: 0.0, bpm: 120.0 },
        BpmEvent { beat: 5.0, bpm: -120.0 },
        BpmEvent { beat: 6.5, bpm: 120.0 },
    ]);

    assert_close(tl.beat_to_seconds(0.0), 0.0, 1e-12);
    assert_close(tl.beat_to_seconds(5.0), 2.5, 1e-12);
    assert_close(tl.beat_to_seconds(6.5), 1.75, 1e-12);
    assert_close(tl.beat_to_seconds(8.0), 2.5, 1e-12);

    // Three solutions inside the backflow band [1.75, 2.5]
    let sols = tl.seconds_to_beat_solutions(1.875);
    assert_eq!(sols.len(), 3);
    assert_close(sols[0].beat, 3.75, 1e-9);
    assert_close(sols[1].beat, 6.25, 1e-9);
    assert_close(sols[2].beat, 6.75, 1e-9);
    assert_close(tl.max_beat_solution(1.875).beat, 6.75, 1e-9);

    // Exact segment boundary t = 2.5 -> half-open [start, next) assigns beat 5 to seg 1, beat 8 to seg 2
    let boundary_sols = tl.seconds_to_beat_solutions(2.5);
    assert_eq!(boundary_sols.len(), 2);
    assert_close(boundary_sols[0].beat, 5.0, 1e-9);
    assert_eq!(boundary_sols[0].segment_index, 1);
    assert_close(boundary_sols[1].beat, 8.0, 1e-9);
    assert_eq!(boundary_sols[1].segment_index, 2);
    assert_close(tl.max_beat_solution(2.5).beat, 8.0, 1e-9);

    // Seconds range over [3.0, 7.0] includes the peak at beat 5 (2.5s) and valley at beat 6.5 (1.75s)
    let (min_s, max_s) = tl.seconds_range_of_beats(3.0, 7.0);
    assert_close(min_s, 1.5, 1e-9);
    assert_close(max_s, 2.5, 1e-9);

    // Reverse range query over [1.75, 2.5] spans all 3 layers
    let ranges = tl.beat_ranges_for_seconds_range(1.75, 2.5);
    assert_eq!(ranges.len(), 3);
}

#[test]
fn bpm_timeline_matches_adr_0010_appendix_a_150030_sequence() {
    // Pure BPM sequence from AAO Editor ADR-0010 Appendix A (49 events, 23 negative)
    const SEQ: &str = "0:225,48:-225,78:225,108:-225,138:225,168:-225,198:225,228:-225,258:225,433:-225,439:225,458:-225,461:225,564.5:225,569.5:-225,574.5:225,582:225,692:-225,724:225,756:-225,788:225,820:-225,852:225,927:-225,929:225,931:-225,933:225,1104:-225,1106:225,1108:-225,1110:225,1112:-225,1114:225,1120:-225,1122:225,1124:-225,1126:225,1128:-225,1130:225,1136:-225,1138:225,1140:-225,1142:225,1144:-225,1146:225,1152:-225,1154:225,1156:-225,1158:225";

    let events: Vec<BpmEvent> = SEQ
        .split(',')
        .map(|pair| {
            let (b, bpm) = pair.split_once(':').unwrap();
            BpmEvent {
                beat: b.parse().unwrap(),
                bpm: bpm.parse().unwrap(),
            }
        })
        .collect();
    assert_eq!(events.len(), 49);

    let tl = BpmTimeline::from_events(&events);
    assert_close(tl.beat_to_seconds(0.0), 0.0, 1e-12);
    // ADR-0010 Appendix A: last note at beat 1160 -> 172.80s (signed accumulation)
    assert_close(tl.beat_to_seconds(1160.0), 172.80, 1e-6);
}

#[test]
fn time_scale_timeline_constant_one_is_identity() {
    let ts = TimeScaleTimeline::constant_one();
    assert_eq!(ts.visual_distance_at(-3.5), -3.5);
    assert_eq!(ts.visual_distance_at(0.0), 0.0);
    assert_eq!(ts.visual_distance_at(12.25), 12.25);
    assert_eq!(ts.visual_distance_range(5.0, 2.0), (2.0, 5.0));
}

#[test]
fn time_scale_timeline_integrates_piecewise_speed_changes_and_zero_time_stop() {
    // [0, 2): 1.0x -> v(2) = 2.0
    // [2, 4): 0.0x (time stop) -> v(3) = 2.0, v(4) = 2.0
    // [4, 6): 2.0x -> v(5) = 4.0, v(6) = 6.0
    // [6, inf): 0.5x -> v(8) = 7.0
    let ts = TimeScaleTimeline::from_keyframes(&[
        TimeScaleKeyframe { time: 4.0, speed: 2.0 },
        TimeScaleKeyframe { time: 2.0, speed: 1.5 }, // overridden by later same-time entry
        TimeScaleKeyframe { time: 2.0, speed: 0.0 },
        TimeScaleKeyframe { time: 6.0, speed: 0.5 },
    ]);

    assert_close(ts.visual_distance_at(-1.0), -1.0, 1e-12);
    assert_close(ts.visual_distance_at(0.0), 0.0, 1e-12);
    assert_close(ts.visual_distance_at(2.0), 2.0, 1e-12);
    assert_close(ts.visual_distance_at(3.5), 2.0, 1e-12);
    assert_close(ts.visual_distance_at(4.0), 2.0, 1e-12);
    assert_close(ts.visual_distance_at(5.0), 4.0, 1e-12);
    assert_close(ts.visual_distance_at(8.0), 7.0, 1e-12);

    let (vmin, vmax) = ts.visual_distance_range(1.0, 5.0);
    assert_close(vmin, 1.0, 1e-12);
    assert_close(vmax, 4.0, 1e-12);
}

#[test]
fn time_scale_timeline_anchors_zero_even_with_negative_time_keyframes_and_handles_negative_speed_extrema() {
    // Negative-time keyframe + negative-speed segment to test extrema range sampling
    let ts = TimeScaleTimeline::from_keyframes(&[
        TimeScaleKeyframe { time: -2.0, speed: 2.0 },
        TimeScaleKeyframe { time: 2.0, speed: -1.0 },
        TimeScaleKeyframe { time: 4.0, speed: 1.0 },
    ]);

    // Anchored so visual_distance_at(0.0) == 0.0
    assert_close(ts.visual_distance_at(0.0), 0.0, 1e-12);
    assert_close(ts.visual_distance_at(-2.0), -4.0, 1e-12);
    assert_close(ts.visual_distance_at(2.0), 4.0, 1e-12);
    assert_close(ts.visual_distance_at(4.0), 2.0, 1e-12);
    assert_close(ts.visual_distance_at(6.0), 4.0, 1e-12);

    // Range [1.0, 5.0] peaks at t=2.0 (v=4.0) and dips at t=4.0 (v=2.0)
    let (vmin, vmax) = ts.visual_distance_range(1.0, 5.0);
    assert_close(vmin, 2.0, 1e-12);
    assert_close(vmax, 4.0, 1e-12);
}
