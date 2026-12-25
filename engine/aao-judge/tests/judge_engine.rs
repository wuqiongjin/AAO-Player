use std::sync::Arc;

use aao_audio::{ClockAnchor, KeySoundId};
use aao_chart::{CompileOptions, compile_chart, parse_chart_json};
use aao_judge::{
    Achievement, FlickSwipeMode, JudgeConfig, JudgeEngine, JudgeGrade, JudgePreset, JudgeViewport,
    SlideRuleMode, TimingBias, TouchEvent, TouchPhase,
};

fn viewport_1334() -> JudgeViewport {
    // 1334x750 tablet tier: lane_w = 154, center_x = 667, hud_bottom_y = 140
    JudgeViewport {
        surface_w: 1334.0,
        surface_h: 750.0,
        center_x: 667.0,
        lane_width: 154.0,
        hud_bottom_y: 140.0,
        mirror: false,
    }
}

fn lane_x(vp: JudgeViewport, lane: f32) -> f32 {
    vp.center_x + (lane - 3.0) * vp.lane_width
}

fn anchor_at(song_sec: f64, rate: f64) -> ClockAnchor {
    // Map host_time_ns = 1_000_000_000 + song_sec * 1e9 / rate
    let host_ns = 1_000_000_000u64 + ((song_sec / rate) * 1_000_000_000.0).round() as u64;
    ClockAnchor::new(host_ns, song_sec, rate, 0.0, 0.0, true, false)
}

fn host_ns_for(anchor: ClockAnchor, song_sec: f64) -> u64 {
    let delta_song = song_sec - anchor.song_time_sec;
    let delta_real_ns = (delta_song / anchor.playback_rate * 1_000_000_000.0).round() as i64;
    anchor.host_time_ns.saturating_add_signed(delta_real_ns)
}

fn make_touch(
    anchor: ClockAnchor,
    song_sec: f64,
    pointer_id: u32,
    phase: TouchPhase,
    x_px: f32,
    y_px: f32,
) -> TouchEvent {
    TouchEvent {
        pointer_id,
        phase,
        x_px,
        y_px,
        host_time_ns: host_ns_for(anchor, song_sec),
        is_historical: false,
    }
}

#[test]
fn slice1_presets_five_tiers_combo_life_fail_without_interrupt_keysounds_and_score() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 0 },
        { "type": "Single", "beat": 4, "lane": 1 },
        { "type": "Single", "beat": 6, "lane": 2 },
        { "type": "Single", "beat": 8, "lane": 3 },
        { "type": "Single", "beat": 10, "lane": 4, "skill": true },
        { "type": "Single", "beat": 12, "lane": 5 }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(json).unwrap(), CompileOptions::default()));
    let vp = viewport_1334();
    let y = 560.0;

    // 1. Comfortable preset (default): ±50 / ±95 / ±125 / ±150ms
    let mut engine = JudgeEngine::new(JudgeConfig::default());
    engine.load_chart(Some(Arc::clone(&chart)));
    let mut audio = Vec::new();

    // Empty lane tap at t = 0.2s -> Stage empty-tap SFX + transient visual, no judge (ADR-0002 §6 / Ticket 19)
    let a0 = anchor_at(0.2, 1.0);
    engine.step(
        &[make_touch(a0, 0.2, 1, TouchPhase::Down, lane_x(vp, 3.0), y)],
        a0,
        0.2,
        vp,
        &mut audio,
    );
    assert_eq!(audio.len(), 1, "empty lane tap must emit Stage key sound");
    assert_eq!(audio[0].id, KeySoundId::Stage);
    assert_eq!(engine.snapshot().empty_taps().count(), 1);
    assert_eq!(engine.snapshot().empty_taps().next().unwrap().visual_lane, 3);
    assert!(engine.snapshot().last_judge.is_none());
    assert_eq!(engine.snapshot().combo, 0);

    // Note 0 at 1.0s: hit at 1.048s (+48ms) -> PERFECT (Comfortable ±50ms), Tap sound, combo=1
    let a1 = anchor_at(1.05, 1.0);
    engine.step(
        &[make_touch(a1, 1.048, 2, TouchPhase::Down, lane_x(vp, 0.0), y)],
        a1,
        1.05,
        vp,
        &mut audio,
    );
    assert_eq!(engine.snapshot().combo, 1);
    assert_eq!(engine.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert_eq!(engine.snapshot().last_judge.unwrap().timing_bias, None);
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].id, KeySoundId::Tap);

    // Note 1 at 2.0s: hit at 1.920s (-80ms) -> GREAT (FAST), Great sound, combo=2
    let a2 = anchor_at(2.0, 1.0);
    engine.step(
        &[make_touch(a2, 1.920, 3, TouchPhase::Down, lane_x(vp, 1.0), y)],
        a2,
        2.0,
        vp,
        &mut audio,
    );
    assert_eq!(engine.snapshot().combo, 2);
    assert_eq!(engine.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);
    assert_eq!(engine.snapshot().last_judge.unwrap().timing_bias, Some(TimingBias::Fast));
    assert_eq!(audio[0].id, KeySoundId::Great);

    // Note 2 at 3.0s: hit at 3.110s (+110ms) -> GOOD (SLOW), breaks combo, NO life loss, Good sound
    let a3 = anchor_at(3.12, 1.0);
    engine.step(
        &[make_touch(a3, 3.110, 4, TouchPhase::Down, lane_x(vp, 2.0), y)],
        a3,
        3.12,
        vp,
        &mut audio,
    );
    assert_eq!(engine.snapshot().combo, 0, "GOOD must break combo");
    assert_eq!(engine.snapshot().life, 1000, "GOOD must not lose life");
    assert_eq!(engine.snapshot().last_judge.unwrap().grade, JudgeGrade::Good);
    assert_eq!(engine.snapshot().last_judge.unwrap().timing_bias, Some(TimingBias::Slow));
    assert_eq!(audio[0].id, KeySoundId::Good);

    // Note 3 at 4.0s: hit at 3.860s (-140ms) -> BAD (FAST), breaks combo, -50 life, Miss sound
    let a4 = anchor_at(4.0, 1.0);
    engine.step(
        &[make_touch(a4, 3.860, 5, TouchPhase::Down, lane_x(vp, 3.0), y)],
        a4,
        4.0,
        vp,
        &mut audio,
    );
    assert_eq!(engine.snapshot().combo, 0);
    assert_eq!(engine.snapshot().life, 950);
    assert_eq!(engine.snapshot().last_judge.unwrap().grade, JudgeGrade::Bad);
    assert_eq!(engine.snapshot().last_judge.unwrap().timing_bias, Some(TimingBias::Fast));
    assert_eq!(audio[0].id, KeySoundId::Miss);

    // Note 4 (Skill) at 5.0s: hit at 4.930s (-70ms) -> GREAT, keeps Skill signature sound!
    let a5 = anchor_at(5.0, 1.0);
    engine.step(
        &[make_touch(a5, 4.930, 6, TouchPhase::Down, lane_x(vp, 4.0), y)],
        a5,
        5.0,
        vp,
        &mut audio,
    );
    assert_eq!(engine.snapshot().combo, 1);
    assert_eq!(audio[0].id, KeySoundId::Skill, "Skill note keeps signature sound on GREAT");

    // Note 5 at 6.0s: untouched past +150ms -> MISS, -100 life, Miss sound
    let a6 = anchor_at(6.2, 1.0);
    engine.step(&[], a6, 6.2, vp, &mut audio);
    assert_eq!(engine.snapshot().combo, 0);
    assert_eq!(engine.snapshot().life, 850);
    assert_eq!(engine.snapshot().last_judge.unwrap().grade, JudgeGrade::Miss);
    assert_eq!(audio[0].id, KeySoundId::Miss);

    let res = engine.session_result();
    assert_eq!(res.judge_preset, JudgePreset::Comfortable);
    assert_eq!(res.slide_rule_mode, SlideRuleMode::OfficialSingleFinger);
    assert_eq!(res.flick_swipe_mode, FlickSwipeMode::FreshTouchOnly);
    assert_eq!(res.perfect, 1);
    assert_eq!(res.great, 2);
    assert_eq!(res.good, 1);
    assert_eq!(res.bad, 1);
    assert_eq!(res.miss, 1);
    assert_eq!(res.max_combo, 2);
    assert_eq!(res.fast_count, 3); // -80, -140, -70
    assert_eq!(res.slow_count, 1); // +110
    assert_eq!(res.achievement, Achievement::Clear);
    // mean_offset_ms over 5 hits: (+48 - 80 + 110 - 140 - 70) / 5 = -132 / 5 = -26.4ms
    assert!((res.mean_offset_ms - (-26.4)).abs() < 0.2, "got {}", res.mean_offset_ms);

    // 2. Official preset (±42ms P) & Strict preset (±33ms P): +45ms is GREAT in Official, GREAT in Strict; +38ms is P in Official, GREAT in Strict
    let mut eng_off = JudgeEngine::new(JudgeConfig {
        preset: JudgePreset::Official,
        ..JudgeConfig::default()
    });
    eng_off.load_chart(Some(Arc::clone(&chart)));
    let a = anchor_at(1.05, 1.0);
    eng_off.step(&[make_touch(a, 1.045, 1, TouchPhase::Down, lane_x(vp, 0.0), y)], a, 1.05, vp, &mut audio);
    assert_eq!(eng_off.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);

    let mut eng_str = JudgeEngine::new(JudgeConfig {
        preset: JudgePreset::Strict,
        ..JudgeConfig::default()
    });
    eng_str.load_chart(Some(Arc::clone(&chart)));
    eng_str.step(&[make_touch(a, 1.038, 1, TouchPhase::Down, lane_x(vp, 0.0), y)], a, 1.05, vp, &mut audio);
    assert_eq!(eng_str.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);

    // 3. AP score equals exact 1,000,000; 10 MISSes drop life to 0 without interrupting, achievement == Fail
    let mut eng_ap = JudgeEngine::new(JudgeConfig::default());
    eng_ap.load_chart(Some(Arc::clone(&chart)));
    for i in 0..6 {
        let t = (i + 1) as f64;
        let a = anchor_at(t, 1.0);
        eng_ap.step(
            &[make_touch(a, t, (i + 1) as u32, TouchPhase::Down, lane_x(vp, i as f32), y)],
            a,
            t,
            vp,
            &mut audio,
        );
    }
    let ap_res = eng_ap.session_result();
    assert_eq!(ap_res.score, 1_000_000);
    assert_eq!(ap_res.achievement, Achievement::AllPerfect);

    // 11 notes -> miss first 10 (life == 0), still hit 11th -> achievement MUST be Fail
    let json11 = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 0 },
        { "type": "Single", "beat": 4, "lane": 0 },
        { "type": "Single", "beat": 6, "lane": 0 },
        { "type": "Single", "beat": 8, "lane": 0 },
        { "type": "Single", "beat": 10, "lane": 0 },
        { "type": "Single", "beat": 12, "lane": 0 },
        { "type": "Single", "beat": 14, "lane": 0 },
        { "type": "Single", "beat": 16, "lane": 0 },
        { "type": "Single", "beat": 18, "lane": 0 },
        { "type": "Single", "beat": 20, "lane": 0 },
        { "type": "Single", "beat": 22, "lane": 3 }
    ]"#;
    let chart11 = Arc::new(compile_chart(&parse_chart_json(json11).unwrap(), CompileOptions::default()));
    let mut eng_fail = JudgeEngine::new(JudgeConfig::default());
    eng_fail.load_chart(Some(chart11));
    let a10 = anchor_at(10.5, 1.0);
    eng_fail.step(&[], a10, 10.5, vp, &mut audio);
    assert_eq!(eng_fail.snapshot().life, 0);
    let a11 = anchor_at(11.0, 1.0);
    eng_fail.step(
        &[make_touch(a11, 11.0, 99, TouchPhase::Down, lane_x(vp, 3.0), y)],
        a11,
        11.0,
        vp,
        &mut audio,
    );
    assert_eq!(eng_fail.snapshot().combo, 1, "must continue playing after 0 HP");
    assert_eq!(eng_fail.session_result().achievement, Achievement::Fail);
}

#[test]
fn slice2_slides_long_vs_curved_mid_drift_single_finger_recatch_and_pause() {
    let vp = viewport_1334();
    let y = 560.0;
    let mut audio = Vec::new();

    // A. Straight 2-pt LongEnd: early -110ms -> GOOD; late +180ms -> PERFECT
    let long_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [{ "beat": 2, "lane": 2 }, { "beat": 6, "lane": 2 }] },
        { "type": "Slide", "connections": [{ "beat": 8, "lane": 4 }, { "beat": 12, "lane": 4 }] }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(long_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(Arc::clone(&chart)));

    // Slide 0: Start at 1.0s, drift completely off-lane at 2.0s (NO MISS, hold active!), release at 2.890s (-110ms -> GOOD)
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active);
    let a = anchor_at(2.0, 1.0);
    eng.step(&[make_touch(a, 2.0, 1, TouchPhase::Move, lane_x(vp, 6.0), y)], a, 2.0, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active, "mid-band drift must NOT stop hold effect/audio");
    assert_eq!(eng.session_result().miss, 0, "mid-band drift must NOT cause MISS");
    let a = anchor_at(2.89, 1.0);
    eng.step(&[make_touch(a, 2.89, 1, TouchPhase::Up, lane_x(vp, 2.0), y)], a, 2.89, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Good);
    assert!(!eng.snapshot().any_hold_active);

    // Slide 1: Start at 4.0s, late release at 6.080s (+80ms in symmetric 5-tier) -> GREAT (SLOW);
    // hold stays active even at 6.040s before Up!
    let a = anchor_at(4.0, 1.0);
    eng.step(&[make_touch(a, 4.0, 2, TouchPhase::Down, lane_x(vp, 4.0), y)], a, 4.0, vp, &mut audio);
    let a = anchor_at(6.04, 1.0);
    eng.step(&[], a, 6.04, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active, "hold must remain active while waiting for late tail release");
    let a = anchor_at(6.08, 1.0);
    eng.step(&[make_touch(a, 6.08, 2, TouchPhase::Up, lane_x(vp, 4.0), y)], a, 6.08, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);
    assert_eq!(eng.snapshot().last_judge.unwrap().timing_bias, Some(TimingBias::Slow));

    // B. Non-straight SlideEnd (curved 2-pt & SP hidden bend): -80ms early release -> MISS (P/M only, [-50, +200])
    let curved_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [{ "beat": 2, "lane": 1 }, { "beat": 6, "lane": 4 }] },
        { "type": "Slide", "connections": [{ "beat": 8, "lane": 2 }, { "beat": 10, "lane": 5, "hidden": true }, { "beat": 12, "lane": 2 }] }
    ]"#;
    let curved = Arc::new(compile_chart(&parse_chart_json(curved_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(curved));
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 1.0), y)], a, 1.0, vp, &mut audio);
    let a = anchor_at(2.92, 1.0);
    eng.step(&[make_touch(a, 2.92, 1, TouchPhase::Up, lane_x(vp, 4.0), y)], a, 2.92, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Miss, "curved SlideEnd -80ms must MISS");

    // SP hidden-bend slide: -40ms is inside [-50, +200] -> PERFECT!
    let a = anchor_at(4.0, 1.0);
    eng.step(&[make_touch(a, 4.0, 2, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 4.0, vp, &mut audio);
    let a = anchor_at(5.96, 1.0);
    eng.step(&[make_touch(a, 5.96, 2, TouchPhase::Up, lane_x(vp, 2.0), y)], a, 5.96, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);

    // C. 3-pt Slide: missed Start -> Tick1 re-catch; early lift before Tick2 -> immediate MISS on Tick2, End still re-catchable!
    let multi_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": 2, "lane": 2 },
            { "beat": 4, "lane": 2 },
            { "beat": 6, "lane": 3 },
            { "beat": 8, "lane": 4 }
        ]}
    ]"#;
    let multi = Arc::new(compile_chart(&parse_chart_json(multi_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(Arc::clone(&multi)));
    // Miss Start at 1.0s
    let a = anchor_at(1.2, 1.0);
    eng.step(&[], a, 1.2, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1, "only Start should MISS");
    // Re-catch Tick1 (2.0s) with fresh Down at 2.05s
    let a = anchor_at(2.05, 1.0);
    eng.step(&[make_touch(a, 2.05, 10, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 2.05, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert!(eng.snapshot().any_hold_active);
    // Lift early at 2.5s (before Tick2 at 3.0s) -> Tick2 immediately MISSes, unbinds, End (4.0s) stays Pending
    let a = anchor_at(2.5, 1.0);
    eng.step(&[make_touch(a, 2.5, 10, TouchPhase::Up, lane_x(vp, 2.5), y)], a, 2.5, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 2, "early lift must immediately MISS Tick2 only");
    assert!(!eng.snapshot().any_hold_active);
    // Mid-band blank period at 3.5s must NOT re-bind or activate hold; unbound Up at End (4.0s) settles PERFECT
    let a = anchor_at(3.5, 1.0);
    eng.step(&[make_touch(a, 3.5, 11, TouchPhase::Down, lane_x(vp, 3.5), y)], a, 3.5, vp, &mut audio);
    assert!(!eng.snapshot().any_hold_active, "mid-band Down after MISS must not bind slide");
    let a = anchor_at(4.0, 1.0);
    eng.step(&[make_touch(a, 4.0, 11, TouchPhase::Up, lane_x(vp, 4.0), y)], a, 4.0, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert_eq!(eng.session_result().perfect, 2);
    assert_eq!(eng.session_result().miss, 2);

    // D. Pause/detach mid-slide must NOT immediately MISS; pre-holding during countdown rebinds on resume (ADR-0002 §3.1(5) B1)
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(multi));
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    eng.on_pause();
    assert_eq!(eng.session_result().miss, 0, "pause must not issue immediate MISS");
    assert!(!eng.snapshot().any_hold_active);
    // Pre-place finger 2 during countdown before resume, then resume and hit Tick1 at 2.02s
    let ap = paused_anchor_at(1.5, 1.0);
    eng.step(&[make_touch(ap, 1.5, 2, TouchPhase::Down, lane_x(vp, 2.0), y)], ap, 1.5, vp, &mut audio);
    let a = anchor_at(2.02, 1.0);
    eng.step(&[], a, 2.02, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);

    // E. 1 finger binds at most 1 slide simultaneously (cannot steal adjacent parallel slide)
    let parallel_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [{ "beat": 2, "lane": 2 }, { "beat": 6, "lane": 2 }] },
        { "type": "Slide", "connections": [{ "beat": 4, "lane": 3 }, { "beat": 8, "lane": 3 }] }
    ]"#;
    let parallel = Arc::new(compile_chart(&parse_chart_json(parallel_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(parallel));
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    // Finger 1 drifts onto lane 3 at t=2.0s -> cannot start Slide 1 because it's already bound to Slide 0 (and it's Move not Down anyway)
    let a = anchor_at(2.0, 1.0);
    eng.step(&[make_touch(a, 2.0, 1, TouchPhase::Move, lane_x(vp, 3.0), y)], a, 2.0, vp, &mut audio);
    let a = anchor_at(2.2, 1.0);
    eng.step(&[], a, 2.2, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1, "Slide 1 Start must expire as MISS, never bound to Finger 1");
}

#[test]
fn slice3_flick_directional_and_slide_end_flick_rules() {
    let vp = viewport_1334();
    let y = 560.0;
    let lw = vp.lane_width;
    let mut audio = Vec::new();

    // A. Normal Flick: judged at Down timestamp, 360° >= 0.30*lw, 80ms post-down grace, early lift -> MISS
    let flick_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 2, "flick": true },
        { "type": "Single", "beat": 4, "lane": 3, "flick": true },
        { "type": "Single", "beat": 6, "lane": 4, "flick": true }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(flick_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));

    // Flick 0 (1.0s): Down at 1.02s (+20ms -> P), Move downward by 0.32*lw at 1.09s -> PERFECT (judged at Down time!)
    let a = anchor_at(1.02, 1.0);
    eng.step(&[make_touch(a, 1.02, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.02, vp, &mut audio);
    assert!(audio.is_empty(), "flick not judged until swipe completes");
    let a = anchor_at(1.09, 1.0);
    eng.step(&[make_touch(a, 1.09, 1, TouchPhase::Move, lane_x(vp, 2.0), y + 0.32 * lw)], a, 1.09, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert_eq!(audio[0].id, KeySoundId::Flick);

    // Flick 1 (2.0s): Down at 2.13s (+130ms -> BAD), 80ms grace extends deadline to 2.21s -> swipe at 2.19s hits BAD!
    let a = anchor_at(2.13, 1.0);
    eng.step(&[make_touch(a, 2.13, 2, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 2.13, vp, &mut audio);
    let a = anchor_at(2.19, 1.0);
    eng.step(&[make_touch(a, 2.19, 2, TouchPhase::Move, lane_x(vp, 3.0) - 0.35 * lw, y)], a, 2.19, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Bad);

    // Flick 2 (3.0s): Down at 3.0s, lift before threshold -> immediate MISS
    let a = anchor_at(3.0, 1.0);
    eng.step(&[
        make_touch(a, 3.0, 3, TouchPhase::Down, lane_x(vp, 4.0), y),
        make_touch(a, 3.02, 3, TouchPhase::Up, lane_x(vp, 4.0) + 0.10 * lw, y),
    ], a, 3.02, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Miss);

    // B. Directional: width-scaled hitbox [min-1.175, max+1.175], width-independent 0.25*lw horiz threshold,
    // pure vertical rejected, reverse -0.45*lw immediate MISS
    let dir_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Directional", "beat": 2, "lane": 2, "direction": "Right", "width": 3 },
        { "type": "Directional", "beat": 4, "lane": 4, "direction": "Left", "width": 2 }
    ]"#;
    let dchart = Arc::new(compile_chart(&parse_chart_json(dir_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(dchart));

    // Dir 0 (lane 2, Right, width 3 -> covers lanes 2, 3, 4; hitbox [0.825, 5.175]):
    // Press at lane 5.1 (inside width-expanded hitbox!), move pure vertical (does NOT trigger!),
    // then move +0.26*lw right (same short threshold as width=1!) -> PERFECT + Directional3 sound!
    let a = anchor_at(1.0, 1.0);
    let x0 = lane_x(vp, 5.1);
    eng.step(&[
        make_touch(a, 1.0, 10, TouchPhase::Down, x0, y),
        make_touch(a, 1.02, 10, TouchPhase::Move, x0, y - 0.80 * lw),
    ], a, 1.02, vp, &mut audio);
    assert!(audio.is_empty(), "pure vertical swipe must not trigger Directional");
    let a = anchor_at(1.04, 1.0);
    eng.step(&[make_touch(a, 1.04, 10, TouchPhase::Move, x0 + 0.26 * lw, y - 0.80 * lw)], a, 1.04, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert_eq!(audio[0].id, KeySoundId::Directional3);

    // Dir 1 (lane 4, Left, width 2): swipe right by +0.46*lw (wrong dir <= -0.45*lw) -> immediate MISS!
    let a = anchor_at(2.0, 1.0);
    let x1 = lane_x(vp, 3.5);
    eng.step(&[
        make_touch(a, 2.0, 11, TouchPhase::Down, x1, y),
        make_touch(a, 2.02, 11, TouchPhase::Move, x1 + 0.46 * lw, y),
    ], a, 2.02, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Miss);

    // C. LongEndFlick (early 5-tier) vs SlideEndFlick (non-straight, [0, +200ms] P/M only)
    let endflick_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [{ "beat": 2, "lane": 2 }, { "beat": 6, "lane": 2, "flick": true }] },
        { "type": "Slide", "connections": [{ "beat": 8, "lane": 1 }, { "beat": 12, "lane": 4, "flick": true }] }
    ]"#;
    let ef = Arc::new(compile_chart(&parse_chart_json(endflick_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(ef));

    // Straight LongEndFlick (End at 3.0s): swipe early at 2.93s (-70ms) -> GREAT!
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 20, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    let a = anchor_at(2.93, 1.0);
    eng.step(&[make_touch(a, 2.93, 20, TouchPhase::Move, lane_x(vp, 2.0) + 0.35 * lw, y)], a, 2.93, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);
    assert_eq!(audio[0].id, KeySoundId::Flick);

    // Curved SlideEndFlick (End at 6.0s): swipe at 6.05s (+50ms in [0, +200ms]) -> PERFECT!
    let a = anchor_at(4.0, 1.0);
    eng.step(&[make_touch(a, 4.0, 21, TouchPhase::Down, lane_x(vp, 1.0), y)], a, 4.0, vp, &mut audio);
    let a = anchor_at(5.98, 1.0);
    eng.step(&[make_touch(a, 5.98, 21, TouchPhase::Move, lane_x(vp, 4.0), y)], a, 5.98, vp, &mut audio);
    let a = anchor_at(6.05, 1.0);
    eng.step(&[make_touch(a, 6.05, 21, TouchPhase::Move, lane_x(vp, 4.0), y - 0.35 * lw)], a, 6.05, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
}

#[test]
fn slice4_adjacent_anti_steal_hud_guard_stacked_notes_and_x_crossing_slides() {
    let vp = viewport_1334();
    let y = 560.0;
    let mut audio = Vec::new();

    // A. Anti-steal ON (default) vs OFF (Official same-lane-first):
    // Note 0 at t=1.000s lane 3, Note 1 at t=1.080s lane 2 (80ms apart > 16ms).
    // Player taps lane 2 at t=1.000s intending to hit Note 0 via adjacent lane.
    let steal_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2.0, "lane": 3 },
        { "type": "Single", "beat": 2.16, "lane": 2 }
    ]"#;
    let schart = Arc::new(compile_chart(&parse_chart_json(steal_json).unwrap(), CompileOptions::default()));

    // Anti-steal ON: Note 0 (earlier by 80ms) wins -> PERFECT!
    let mut eng_on = JudgeEngine::new(JudgeConfig {
        adjacent_lane_anti_steal: true,
        ..JudgeConfig::default()
    });
    eng_on.load_chart(Some(Arc::clone(&schart)));
    let a = anchor_at(1.0, 1.0);
    eng_on.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    assert!(!eng_on.is_note_visible(0), "anti-steal ON must consume earlier Note 0");
    assert!(eng_on.is_note_visible(1), "later Note 1 must stay pending");
    assert_eq!(eng_on.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);

    // Anti-steal OFF (Official): same-lane Note 1 wins -> GREAT (-80ms)!
    let mut eng_off = JudgeEngine::new(JudgeConfig {
        adjacent_lane_anti_steal: false,
        ..JudgeConfig::default()
    });
    eng_off.load_chart(Some(Arc::clone(&schart)));
    eng_off.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    assert!(eng_off.is_note_visible(0), "official mode leaves adjacent Note 0 pending");
    assert!(!eng_off.is_note_visible(1), "official mode steals same-lane Note 1");
    assert_eq!(eng_off.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);

    // Late-residual guard under Anti-steal ON:
    // If player skips Note 0 (now +80ms late > +50ms PERFECT) and taps lane 2 right at t=1.080s for Note 1 (0ms PERFECT),
    // Note 1 (on-lane PERFECT) MUST win over late-residual Note 0!
    let mut eng_guard = JudgeEngine::new(JudgeConfig {
        adjacent_lane_anti_steal: true,
        ..JudgeConfig::default()
    });
    eng_guard.load_chart(Some(schart));
    let a = anchor_at(1.08, 1.0);
    eng_guard.step(&[make_touch(a, 1.08, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.08, vp, &mut audio);
    assert!(eng_guard.is_note_visible(0), "late residual adjacent note must NOT steal on-lane PERFECT");
    assert!(!eng_guard.is_note_visible(1), "on-lane PERFECT Note 1 must win");
    assert_eq!(eng_guard.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);

    // B. Y-axis HUD guard: touch inside top HUD (y < 0.25*H = 187.5) is ignored!
    let hud_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 3 }
    ]"#;
    let hchart = Arc::new(compile_chart(&parse_chart_json(hud_json).unwrap(), CompileOptions::default()));
    let mut eng_hud = JudgeEngine::new(JudgeConfig::default());
    eng_hud.load_chart(Some(hchart));
    let a = anchor_at(1.0, 1.0);
    eng_hud.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 3.0), 100.0)], a, 1.0, vp, &mut audio);
    assert!(eng_hud.is_note_visible(0), "tap inside HUD region must be ignored");
    assert!(audio.is_empty());

    // C. Stacked identical (beat, lane) notes: 1 Down consumes strictly 1 note; 2 fingers hit both!
    let stacked_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 3 },
        { "type": "Single", "beat": 2, "lane": 3 }
    ]"#;
    let stchart = Arc::new(compile_chart(&parse_chart_json(stacked_json).unwrap(), CompileOptions::default()));
    let mut eng_st = JudgeEngine::new(JudgeConfig::default());
    eng_st.load_chart(Some(stchart));
    let a = anchor_at(1.0, 1.0);
    eng_st.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 1.0, vp, &mut audio);
    assert_eq!(eng_st.snapshot().combo, 1, "single Down must consume at most 1 note");
    assert!(!eng_st.is_note_visible(0) && eng_st.is_note_visible(1));
    eng_st.step(&[make_touch(a, 1.01, 2, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 1.01, vp, &mut audio);
    assert_eq!(eng_st.snapshot().combo, 2, "second finger consumes the stacked twin");

    // D. SlideEnd(Up) and Single(Down) at identical (beat, lane) are orthogonal + X-crossing dual slides
    let xcross_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": 2, "lane": 1 },
            { "beat": 4, "lane": 3 },
            { "beat": 6, "lane": 5 }
        ]},
        { "type": "Slide", "connections": [
            { "beat": 2, "lane": 5 },
            { "beat": 4, "lane": 3 },
            { "beat": 6, "lane": 1 }
        ]},
        { "type": "Single", "beat": 6, "lane": 5 }
    ]"#;
    let xchart = Arc::new(compile_chart(&parse_chart_json(xcross_json).unwrap(), CompileOptions::default()));
    let mut eng_x = JudgeEngine::new(JudgeConfig::default());
    eng_x.load_chart(Some(xchart));
    let a = anchor_at(1.0, 1.0);
    eng_x.step(&[
        make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 1.0), y),
        make_touch(a, 1.0, 2, TouchPhase::Down, lane_x(vp, 5.0), y),
    ], a, 1.0, vp, &mut audio);
    assert_eq!(eng_x.snapshot().combo, 2);
    // Both fingers cross lane 3 at t=2.0s -> both SlideTicks hit PERFECT independently!
    let a = anchor_at(2.0, 1.0);
    eng_x.step(&[
        make_touch(a, 2.0, 1, TouchPhase::Move, lane_x(vp, 3.0), y),
        make_touch(a, 2.0, 2, TouchPhase::Move, lane_x(vp, 3.0), y),
    ], a, 2.0, vp, &mut audio);
    assert_eq!(eng_x.snapshot().combo, 4, "both X-crossing ticks must resolve independently");
    // At t=3.0s: finger 1 releases Slide 0 End (lane 5), finger 2 releases Slide 1 End (lane 1),
    // AND finger 3 taps Single (lane 5) at exact same beat/lane!
    let a = anchor_at(3.0, 1.0);
    eng_x.step(&[
        make_touch(a, 3.0, 1, TouchPhase::Up, lane_x(vp, 5.0), y),
        make_touch(a, 3.0, 2, TouchPhase::Up, lane_x(vp, 1.0), y),
        make_touch(a, 3.0, 3, TouchPhase::Down, lane_x(vp, 5.0), y),
    ], a, 3.0, vp, &mut audio);
    let r = eng_x.session_result();
    assert_eq!(r.perfect, 7);
    assert_eq!(r.achievement, Achievement::AllPerfect);
}

#[test]
fn slice5_practice_mode_rate_start_seconds_mirror_and_extreme_charts() {
    let vp = viewport_1334();
    let y = 560.0;
    let lw = vp.lane_width;
    let mut audio = Vec::new();

    // A. Practice mode: playbackRate = 0.5 -> windows scale in physical real-time ms (`dt_real = dt_song / rate`)
    // Also score == 0 & is_practice == true!
    let rate_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 2 },
        { "type": "Single", "beat": 4, "lane": 3 }
    ]"#;
    let rchart = Arc::new(compile_chart(&parse_chart_json(rate_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(rchart));
    // At rate 0.5x, song_dt = +30ms => real_dt = +30ms / 0.5 = +60ms => GREAT in Comfortable (±50ms P)!
    let a = anchor_at(1.03, 0.5);
    eng.step(&[make_touch(a, 1.03, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.03, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);
    assert!(eng.snapshot().is_practice);
    assert_eq!(eng.snapshot().score, 0, "practice mode score must remain 0");
    // At rate 0.5x, song_dt = +20ms => real_dt = +40ms => PERFECT!
    let a = anchor_at(2.02, 0.5);
    eng.step(&[make_touch(a, 2.02, 2, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 2.02, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert_eq!(eng.session_result().score, 0);
    assert!(eng.session_result().is_practice);

    // B. Mid-song startSeconds cuts through a slide: Start skipped, End seamlessly caught!
    let start_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 1 },
        { "type": "Slide", "connections": [{ "beat": 4, "lane": 3 }, { "beat": 8, "lane": 3 }] }
    ]"#;
    let stchart = Arc::new(compile_chart(&parse_chart_json(start_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig {
        start_seconds: 2.5,
        ..JudgeConfig::default()
    });
    eng.load_chart(Some(stchart));
    assert!(!eng.is_note_visible(0), "note before startSeconds must be skipped");
    assert!(!eng.is_note_visible(1), "slide Start before startSeconds must be skipped");
    assert!(eng.is_note_visible(2), "slide End after startSeconds remains playable");
    // Mid-band Down at 3.0s does not bind; unbound Up in End (4.0s) tail window settles AP on 1 active note
    let a = anchor_at(3.0, 1.0);
    eng.step(&[make_touch(a, 3.0, 1, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 3.0, vp, &mut audio);
    assert!(!eng.snapshot().any_hold_active);
    let a = anchor_at(4.0, 1.0);
    eng.step(&[make_touch(a, 4.0, 1, TouchPhase::Up, lane_x(vp, 3.0), y)], a, 4.0, vp, &mut audio);
    let r = eng.session_result();
    assert_eq!(r.total_notes, 1);
    assert_eq!(r.perfect, 1);
    assert_eq!(r.miss, 0);
    assert_eq!(r.score, 0);
    assert!(r.is_practice);

    // C. Invincible prevents HP loss and classifies as practice
    let inv_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 3 }
    ]"#;
    let ichart = Arc::new(compile_chart(&parse_chart_json(inv_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig {
        invincible: true,
        ..JudgeConfig::default()
    });
    eng.load_chart(Some(ichart));
    let a = anchor_at(1.5, 1.0);
    eng.step(&[], a, 1.5, vp, &mut audio);
    assert_eq!(eng.snapshot().life, 1000, "invincible must prevent life loss");
    assert!(eng.session_result().is_practice);
    assert_eq!(eng.session_result().achievement, Achievement::Clear);

    // D. Mirror flips lane AND Directional swipe direction!
    let mir_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Directional", "beat": 2, "lane": 1, "direction": "Right", "width": 2 }
    ]"#;
    let mchart = Arc::new(compile_chart(&parse_chart_json(mir_json).unwrap(), CompileOptions::default()));
    let vp_mir = JudgeViewport { mirror: true, ..vp };
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(mchart));
    // Mirrored: lane 1 -> 5, Right -> Left (covers lanes 5, 4); swipe LEFT (-0.3*lw) hits PERFECT!
    let a = anchor_at(1.0, 1.0);
    let x = lane_x(vp_mir, 4.5);
    eng.step(&[
        make_touch(a, 1.0, 1, TouchPhase::Down, x, y),
        make_touch(a, 1.02, 1, TouchPhase::Move, x - 0.30 * lw, y),
    ], a, 1.02, vp_mir, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);

    // E. Extreme charts: out-of-range lanes (< 0 / > 6) edge-clamped to x=0 / x=surface_w,
    // backflow folded slide resolves monotonically without deadlock, pre-origin notes skipped.
    let extreme_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "BPM", "beat": 5, "bpm": -120 },
        { "type": "BPM", "beat": 6.5, "bpm": 120 },
        { "type": "Single", "beat": -1, "lane": 3 },
        { "type": "Single", "beat": 2, "lane": -2 },
        { "type": "Single", "beat": 2, "lane": 8 },
        { "type": "Slide", "connections": [
            { "beat": 3, "lane": 0 },
            { "beat": 5, "lane": 2 },
            { "beat": 6.5, "lane": 4 },
            { "beat": 7, "lane": 6 }
        ]}
    ]"#;
    let echart = Arc::new(compile_chart(&parse_chart_json(extreme_json).unwrap(), CompileOptions::default()));
    assert_eq!(echart.pre_origin_skipped_count, 1);
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(Arc::clone(&echart)));

    // Hit lane -2 at x=0.0 (left screen edge) and lane 8 at x=surface_w (right screen edge) at t=1.0s!
    let a = anchor_at(1.0, 1.0);
    eng.step(&[
        make_touch(a, 1.0, 1, TouchPhase::Down, 0.0, y),
        make_touch(a, 1.0, 2, TouchPhase::Down, vp.surface_w, y),
    ], a, 1.0, vp, &mut audio);
    assert_eq!(eng.snapshot().combo, 2, "out-of-range lanes must be hittable at screen edges");

    // Advance past entire backflow folded slide -> must cleanly expire every folded node without deadlock!
    let a = anchor_at(3.5, 1.0);
    eng.step(&[], a, 3.5, vp, &mut audio);
    let res = eng.session_result();
    assert_eq!(res.perfect + res.miss, res.total_notes, "all extreme chart notes must resolve");
    assert_eq!(res.total_notes, 6);
}

#[test]
fn spec_review_regressions_extreme_out_of_range_pre_origin_slide_and_fc_guard() {
    let vp = viewport_1334();
    let y = 560.0;
    let mut audio = Vec::new();

    // 1. Far out-of-range lanes (lane = -5 and lane = +12) must still be hittable at screen edges x=0 / x=surface_w!
    let oor_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": -5 },
        { "type": "Single", "beat": 2, "lane": 12 },
        { "type": "Single", "beat": 4, "lane": 3 }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(oor_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let a = anchor_at(1.0, 1.0);
    eng.step(&[
        make_touch(a, 1.0, 1, TouchPhase::Down, 0.0, y),
        make_touch(a, 1.0, 2, TouchPhase::Down, vp.surface_w, y),
    ], a, 1.0, vp, &mut audio);
    assert_eq!(eng.snapshot().combo, 2, "far out-of-range lanes -5 and +12 must be hittable at edges");
    // Mid-song query before 3rd note resolves must NOT prematurely report FullCombo!
    assert_eq!(eng.session_result().achievement, Achievement::Clear);

    // 2. Pre-origin-clipped normal slide (Start at beat -1 < 0, Tick at beat 2, End at beat 4)
    // must NOT be misclassified as folded: catching Tick binds finger and releasing at End hits PERFECT!
    let pre_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": -1, "lane": 2 },
            { "beat": 2, "lane": 2 },
            { "beat": 4, "lane": 3 }
        ]}
    ]"#;
    let pchart = Arc::new(compile_chart(&parse_chart_json(pre_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(pchart));
    let a = anchor_at(1.02, 1.0);
    eng.step(&[make_touch(a, 1.02, 10, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.02, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active, "pre-origin-clipped normal slide must still bind hold on Tick");
    let a = anchor_at(2.0, 1.0);
    eng.step(&[make_touch(a, 2.0, 10, TouchPhase::Up, lane_x(vp, 3.0), y)], a, 2.0, vp, &mut audio);
    let r = eng.session_result();
    assert_eq!(r.perfect, 2);
    assert_eq!(r.achievement, Achievement::AllPerfect);
}


#[test]
fn straight_long_symmetric_late_miss_and_backflow_prestart_auto_hold_with_clean_tail_release() {
    let vp = viewport_1334();
    let y = 560.0;
    let lw = vp.lane_width;
    let mut audio = Vec::new();

    // 1. Straight LongEnd & LongEndFlick expire at +bad_ms (150ms), NOT +200ms!
    let long_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [{ "beat": 2, "lane": 1 }, { "beat": 4, "lane": 1 }] },
        { "type": "Slide", "connections": [{ "beat": 6, "lane": 3 }, { "beat": 8, "lane": 3, "flick": true }] }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(long_json).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));

    // Slide 0: Start at 1.0s, End at 2.0s; release at 2.165s (+165ms > 150ms) -> expired MISS!
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 1.0), y)], a, 1.0, vp, &mut audio);
    let a = anchor_at(2.165, 1.0);
    eng.step(&[make_touch(a, 2.165, 1, TouchPhase::Up, lane_x(vp, 1.0), y)], a, 2.165, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1, "straight LongEnd > +150ms must MISS");

    // Slide 1 (LongEndFlick): Start at 3.0s, End at 4.0s; swipe at 4.120s (+120ms -> GOOD SLOW!)
    let a = anchor_at(3.0, 1.0);
    eng.step(&[make_touch(a, 3.0, 2, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 3.0, vp, &mut audio);
    let a = anchor_at(4.12, 1.0);
    eng.step(&[make_touch(a, 4.12, 2, TouchPhase::Move, lane_x(vp, 3.0) + 0.35 * lw, y)], a, 4.12, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Good);
    assert_eq!(eng.snapshot().last_judge.unwrap().timing_bias, Some(TimingBias::Slow));

    // 2. Backflow slide mimicking 150030 opening:
    // BPM 0:120, 8:-120, 12:120 -> beat 8 = 4.0s, beat 12 = 2.0s, beat 16 = 4.0s, beat 18 = 5.0s
    // Slide: Start(beat 8, 4.0s, lane 6) -> hidden(beat 12, 2.0s, lane 6) -> hidden(beat 16, 4.0s, lane 6) -> Tick(beat 17, 4.5s, lane 5) -> End(beat 18, 5.0s, lane 5)
    let bf_json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "BPM", "beat": 8, "bpm": -120 },
        { "type": "BPM", "beat": 12, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": 8, "lane": 6 },
            { "beat": 12, "lane": 6, "hidden": true },
            { "beat": 16, "lane": 6, "hidden": true },
            { "beat": 17, "lane": 5 },
            { "beat": 18, "lane": 5 }
        ]}
    ]"#;
    let bf_chart = Arc::new(compile_chart(&parse_chart_json(bf_json).unwrap(), CompileOptions::default()));
    let mut bf_eng = JudgeEngine::new(JudgeConfig::default());
    bf_eng.load_chart(Some(bf_chart));

    // At t=3.0s (during hidden backflow [2.0s, 4.0s) BEFORE Start at 4.0s), NO touch is held,
    // yet screen must auto-hold active bands!
    let a = anchor_at(3.0, 1.0);
    bf_eng.step(&[], a, 3.0, vp, &mut audio);
    assert!(bf_eng.snapshot().any_hold_active, "pre-Start backflow hidden bands must auto-hold");
    assert_eq!(bf_eng.snapshot().active_holds().count(), 2);

    // At t=4.0s, tap Start (lane 6), slide to lane 5 through Tick (4.5s), release at End (5.0s) -> ALL PERFECT!
    let a = anchor_at(4.0, 1.0);
    bf_eng.step(&[make_touch(a, 4.0, 10, TouchPhase::Down, lane_x(vp, 6.0), y)], a, 4.0, vp, &mut audio);
    assert!(bf_eng.snapshot().any_hold_active);
    let a = anchor_at(4.51, 1.0);
    bf_eng.step(&[make_touch(a, 4.51, 10, TouchPhase::Move, lane_x(vp, 5.0), y)], a, 4.51, vp, &mut audio);
    let a = anchor_at(5.0, 1.0);
    bf_eng.step(&[make_touch(a, 5.0, 10, TouchPhase::Up, lane_x(vp, 5.0), y)], a, 5.0, vp, &mut audio);
    let r = bf_eng.session_result();
    assert_eq!(r.perfect, 3, "Start + Tick + End across backflow slide must all be PERFECT");
    assert_eq!(r.miss, 0);
    assert_eq!(r.achievement, Achievement::AllPerfect);
}


#[test]
fn real_150030_opening_backflow_slide_auto_holds_then_completes_on_release() {
    let chart_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local-assets/test-media/charts/150030.json");
    if !chart_path.exists() {
        if std::env::var("AAO_REQUIRE_REAL_MEDIA").as_deref() == Ok("1") {
            panic!("Missing stress chart 150030 at {}", chart_path.display());
        }
        return;
    }
    let raw = std::fs::read_to_string(&chart_path).expect("read 150030.json");
    let chart = Arc::new(compile_chart(&parse_chart_json(&raw).unwrap(), CompileOptions::default()));
    let vp = viewport_1334();
    let y = 560.0;
    let mut audio = Vec::new();

    // Start at 4.9s (inside opening backflow region [4.8s, 12.8s) before Slide #13 Start at 12.8s)
    let mut eng = JudgeEngine::new(JudgeConfig {
        start_seconds: 4.9,
        ..JudgeConfig::default()
    });
    eng.load_chart(Some(Arc::clone(&chart)));

    // No finger pressed at t=6.0s -> pre-Start hidden backflow bands must auto-hold!
    let a = anchor_at(6.0, 1.0);
    eng.step(&[], a, 6.0, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active, "150030 opening backflow must auto-hold before Start");
    assert_eq!(eng.snapshot().active_holds().count(), 8);

    // At t=12.8s, tap Start on lane 6, slide to lane 5 for Tick (13.067s), release at End (13.333s)
    let a = anchor_at(12.8, 1.0);
    eng.step(&[make_touch(a, 12.8, 1, TouchPhase::Down, lane_x(vp, 6.0), y)], a, 12.8, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active);
    let a = anchor_at(13.08, 1.0);
    eng.step(&[make_touch(a, 13.08, 1, TouchPhase::Move, lane_x(vp, 5.0), y)], a, 13.08, vp, &mut audio);
    let a = anchor_at(13.333, 1.0);
    eng.step(&[make_touch(a, 13.333, 1, TouchPhase::Up, lane_x(vp, 5.0), y)], a, 13.333, vp, &mut audio);

    let res = eng.session_result();
    assert!(res.perfect >= 3, "Slide #13 Start + Tick + End must all hit PERFECT, got {res:?}");
}


#[test]
fn slide_clip_times_track_unhit_early_lift_pre_origin_skip_and_folded_guards() {
    // Part 1: Multi-node slide clip time: unhit stays -INF, early lift freezes at t_lift.
    let raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":2,"lane":2},
            {"beat":4,"lane":2},
            {"beat":6,"lane":2}
        ]}
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(raw).unwrap(), CompileOptions::default()));
    let vp = viewport_1334();
    let y = 560.0;
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let mut audio = Vec::new();

    // Unhit past Start (t=1.08s): clip time remains -INF so renderer draws full unhit band below line.
    let a = anchor_at(1.08, 1.0);
    eng.step(&[], a, 1.08, vp, &mut audio);
    assert!(eng.slide_clip_times()[0].is_infinite() && eng.slide_clip_times()[0].is_sign_negative());
    assert_eq!(eng.finished_slides(), &[false]);

    // Restart, hold Start at 1.0s, continue holding at 1.4s, then lift early at 1.5s before Tick(2.0s):
    // clip time must track up to ~1.5s and freeze there so consumed [1.0, 1.5] never re-appears.
    eng.reset_for_start(0.0);
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.0, vp, &mut audio);
    assert!((eng.slide_clip_times()[0] - 1.0).abs() < 1e-6);

    let a = anchor_at(1.4, 1.0);
    eng.step(&[], a, 1.4, vp, &mut audio);
    assert!((eng.slide_clip_times()[0] - 1.4).abs() < 1e-6);

    let a = anchor_at(1.5, 1.0);
    eng.step(&[make_touch(a, 1.5, 1, TouchPhase::Up, lane_x(vp, 2.0), y)], a, 1.5, vp, &mut audio);
    let frozen_clip = eng.slide_clip_times()[0];
    assert!((frozen_clip - 1.4).abs() < 1e-6 || (frozen_clip - 1.5).abs() < 1e-6);

    let a = anchor_at(1.6, 1.0);
    eng.step(&[], a, 1.6, vp, &mut audio);
    assert!(
        (eng.slide_clip_times()[0] - frozen_clip).abs() < 1e-9,
        "frozen early-lift clip must not jump back or advance while unbound"
    );

    // Part 2: Pre-origin Start-skipped slide (Start at beat -2 < t=0, End at beat 4 -> first visible node is End)
    // must NOT trigger pre_start_auto_hold!
    let pre_origin_raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":-2,"lane":3},
            {"beat":4,"lane":3}
        ]}
    ]"#;
    let pre_chart = Arc::new(compile_chart(&parse_chart_json(pre_origin_raw).unwrap(), CompileOptions::default()));
    let mut pre_eng = JudgeEngine::new(JudgeConfig::default());
    pre_eng.load_chart(Some(pre_chart));
    let a = anchor_at(0.5, 1.0);
    pre_eng.step(&[], a, 0.5, vp, &mut audio);
    assert!(!pre_eng.snapshot().any_hold_active, "pre-origin Start-skipped slide must not trigger pre_start_auto_hold");
    assert!(pre_eng.slide_clip_times()[0].is_infinite() && pre_eng.slide_clip_times()[0].is_sign_negative());

    // Part 3: Folded slide with Start/End reversed under negative BPM must NOT trigger pre_start_auto_hold!
    let folded_raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"BPM","beat":2,"bpm":-120},
        {"type":"BPM","beat":6,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":2,"lane":1},
            {"beat":4,"lane":2},
            {"beat":8,"lane":3}
        ]}
    ]"#;
    let folded_chart = Arc::new(compile_chart(&parse_chart_json(folded_raw).unwrap(), CompileOptions::default()));
    let mut folded_eng = JudgeEngine::new(JudgeConfig::default());
    folded_eng.load_chart(Some(folded_chart));
    let a = anchor_at(0.5, 1.0);
    folded_eng.step(&[], a, 0.5, vp, &mut audio);
    assert!(!folded_eng.snapshot().any_hold_active, "folded slide must not trigger pre_start_auto_hold");
}

#[test]
fn recatch_slide_end_flick_does_not_hang_and_completes_cleanly() {
    let vp = viewport_1334();
    let y = 560.0;
    let mut audio = Vec::new();

    // Part A: Straight long with End flick; miss Start, recatch End with Down (FlickArmed), then swipe.
    let straight_raw = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": 2, "lane": 2 },
            { "beat": 6, "lane": 2, "flick": true }
        ] }
    ]"#;
    let straight_chart = Arc::new(compile_chart(
        &parse_chart_json(straight_raw).unwrap(),
        CompileOptions::default(),
    ));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(straight_chart));

    // Expire Start (t=1.0s) as MISS.
    let a = anchor_at(1.25, 1.0);
    eng.step(&[], a, 1.25, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1);

    // Down on End(flick) at t=3.0s -> enters FlickArmed without hanging in check_held_slide_ticks.
    let a = anchor_at(3.0, 1.0);
    eng.step(
        &[make_touch(a, 3.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)],
        a,
        3.0,
        vp,
        &mut audio,
    );
    assert_eq!(eng.finished_slides(), &[false]);
    assert!(!eng.snapshot().any_hold_active);

    // Swipe right at t=3.01s -> completes End flick as PERFECT and finishes slide.
    let a = anchor_at(3.01, 1.0);
    eng.step(
        &[make_touch(a, 3.01, 1, TouchPhase::Move, lane_x(vp, 2.0) + 80.0, y)],
        a,
        3.01,
        vp,
        &mut audio,
    );
    let res = eng.session_result();
    assert_eq!(res.perfect, 1);
    assert_eq!(res.miss, 1);
    assert_eq!(eng.finished_slides(), &[true]);
    assert_eq!(eng.snapshot().combo, 1);

    // Part B: Multi-node curved slide with End flick; recatch End with Down (FlickArmed), then timeout -> MISS.
    let curved_raw = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Slide", "connections": [
            { "beat": 2, "lane": 1 },
            { "beat": 4, "lane": 2 },
            { "beat": 6, "lane": 3, "flick": true }
        ] }
    ]"#;
    let curved_chart = Arc::new(compile_chart(
        &parse_chart_json(curved_raw).unwrap(),
        CompileOptions::default(),
    ));
    let mut eng2 = JudgeEngine::new(JudgeConfig::default());
    eng2.load_chart(Some(curved_chart));

    let a = anchor_at(2.3, 1.0);
    eng2.step(&[], a, 2.3, vp, &mut audio);
    assert_eq!(eng2.session_result().miss, 2);

    // Down on End(flick) at t=3.05s (within [0, +200ms]) -> FlickArmed, step() must return and keep slide open.
    let a = anchor_at(3.05, 1.0);
    eng2.step(
        &[make_touch(a, 3.05, 2, TouchPhase::Down, lane_x(vp, 3.0), y)],
        a,
        3.05,
        vp,
        &mut audio,
    );
    assert_eq!(eng2.finished_slides(), &[false]);

    // Advance past FlickArmed deadline without swiping -> expires as MISS and finishes slide.
    let a = anchor_at(3.5, 1.0);
    eng2.step(&[], a, 3.5, vp, &mut audio);
    assert_eq!(eng2.session_result().miss, 3);
    assert_eq!(eng2.finished_slides(), &[true]);
}

#[test]
fn issue18_slide_band_lifecycle_node_independence_no_midband_recatch_and_tick_timeout_unbind() {
    let vp = viewport_1334();
    let y = 560.0;
    let mut audio = Vec::new();

    // 1. 2-point straight long: missed Start hides [Start, End] immediately after late window,
    //    rejects mid-band Down, keeps End alive for unbound tail Up (symmetric 5-tier).
    let straight_raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[{"beat":2,"lane":2},{"beat":6,"lane":2}]}
    ]"#;
    let straight_chart = Arc::new(compile_chart(&parse_chart_json(straight_raw).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(Arc::clone(&straight_chart)));

    // Within Start late window (1.0s + 100ms): band still visible, late press would still work.
    let a = anchor_at(1.10, 1.0);
    eng.step(&[], a, 1.10, vp, &mut audio);
    assert_eq!(eng.hidden_bands(), &[false], "band must remain visible while Start is inside late window");
    assert_eq!(eng.session_result().miss, 0);

    // Late hit inside Start late window works (reset after verifying).
    eng.step(&[make_touch(a, 1.10, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 1.10, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Good);
    assert_eq!(eng.hidden_bands(), &[false]);
    assert!(eng.snapshot().any_hold_active);

    // Reset and let Start expire past bad_ms (+150ms -> 1.16s).
    eng.reset_for_start(0.0);
    let a = anchor_at(1.16, 1.0);
    eng.step(&[], a, 1.16, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1);
    assert_eq!(eng.hidden_bands(), &[true], "[Start, End] must hide immediately when Start MISSes");
    assert!(!eng.finished_slides()[0], "End must remain independent and playable");
    assert!(eng.is_note_visible(1), "End node stays visible after Start MISS");

    // Mid-band Down at 2.0s must NOT bind or activate hold.
    let a = anchor_at(2.0, 1.0);
    eng.step(&[make_touch(a, 2.0, 2, TouchPhase::Down, lane_x(vp, 2.0), y)], a, 2.0, vp, &mut audio);
    assert!(!eng.snapshot().any_hold_active, "mid-band Down must not bind missed slide");

    // Unbound Up at End +80ms (3.08s) settles straight LongEnd as GREAT (SLOW).
    let a = anchor_at(3.08, 1.0);
    eng.step(&[make_touch(a, 3.08, 2, TouchPhase::Up, lane_x(vp, 2.0), y)], a, 3.08, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Great);
    assert_eq!(eng.snapshot().last_judge.unwrap().timing_bias, Some(TimingBias::Slow));
    assert!(eng.finished_slides()[0]);

    // 2. 2-point curved slide & 2-point flick-end slide: missed Start hides band, End stays independent.
    let curved_and_flick_raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[{"beat":2,"lane":1},{"beat":6,"lane":3}]},
        {"type":"Slide","connections":[{"beat":8,"lane":4},{"beat":12,"lane":5,"flick":true}]}
    ]"#;
    let cf_chart = Arc::new(compile_chart(&parse_chart_json(curved_and_flick_raw).unwrap(), CompileOptions::default()));
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(cf_chart));
    let a = anchor_at(1.20, 1.0);
    eng.step(&[], a, 1.20, vp, &mut audio);
    assert_eq!(eng.hidden_bands(), &[true, false]);
    // Unbound Up before curved End window (-80ms = 2.92s) must NOT falsely MISS the unbound End.
    let a = anchor_at(2.92, 1.0);
    eng.step(&[make_touch(a, 2.92, 3, TouchPhase::Up, lane_x(vp, 3.0), y)], a, 2.92, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1, "early unbound Up outside window must not miss End");
    // Unbound Up inside curved End window (+120ms = 3.12s) -> PERFECT.
    let a = anchor_at(3.12, 1.0);
    eng.step(&[make_touch(a, 3.12, 4, TouchPhase::Up, lane_x(vp, 3.0), y)], a, 3.12, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);

    // Slide 1 (flick end): miss Start at 4.0s, band hides, End(flick) at 6.0s recatches by swipe.
    let a = anchor_at(4.20, 1.0);
    eng.step(&[], a, 4.20, vp, &mut audio);
    assert_eq!(eng.hidden_bands(), &[true, true]);
    let a = anchor_at(6.02, 1.0);
    eng.step(&[make_touch(a, 6.02, 5, TouchPhase::Down, lane_x(vp, 5.0), y)], a, 6.02, vp, &mut audio);
    let a = anchor_at(6.05, 1.0);
    eng.step(&[make_touch(a, 6.05, 5, TouchPhase::Move, lane_x(vp, 5.0) + vp.lane_width * 0.6, y)], a, 6.05, vp, &mut audio);
    assert_eq!(eng.snapshot().last_judge.unwrap().grade, JudgeGrade::Perfect);
    assert!(eng.finished_slides()[1]);

    // 3. Multi-point slide with hidden transition sub-segments:
    //    Start(1.0) -> hidden(1.5) -> Tick1(2.0) -> hidden(2.5) -> Tick2(3.0) -> End(4.0)
    //    bands: [0,1] = [Start..Tick1], [2,3] = [Tick1..Tick2], [4] = [Tick2..End]
    let multi_hidden_raw = r#"[
        {"type":"BPM","beat":0,"bpm":120},
        {"type":"Slide","connections":[
            {"beat":2,"lane":1},
            {"beat":3,"lane":2,"hidden":true},
            {"beat":4,"lane":3},
            {"beat":5,"lane":4,"hidden":true},
            {"beat":6,"lane":5},
            {"beat":8,"lane":5}
        ]}
    ]"#;
    let mh_chart = Arc::new(compile_chart(&parse_chart_json(multi_hidden_raw).unwrap(), CompileOptions::default()));
    assert_eq!(mh_chart.bands.len(), 5);
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(Arc::clone(&mh_chart)));

    // 3a. Miss Start -> ONLY [Start..Tick1] (bands 0,1) hide; [Tick1..Tick2] (2,3) & [Tick2..End] (4) stay visible.
    let a = anchor_at(1.20, 1.0);
    eng.step(&[], a, 1.20, vp, &mut audio);
    assert_eq!(eng.hidden_bands(), &[true, true, false, false, false]);

    // Recatch Tick1 at 2.02s -> binds hold.
    let a = anchor_at(2.02, 1.0);
    eng.step(&[make_touch(a, 2.02, 10, TouchPhase::Down, lane_x(vp, 3.0), y)], a, 2.02, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active);

    // Early lift at 2.40s before Tick2(3.0s) -> Tick2 MISSes, BOTH [Tick1..Tick2] (2,3) AND [Tick2..End] (4) hide immediately!
    let a = anchor_at(2.40, 1.0);
    eng.step(&[make_touch(a, 2.40, 10, TouchPhase::Up, lane_x(vp, 3.5), y)], a, 2.40, vp, &mut audio);
    assert!(!eng.snapshot().any_hold_active);
    assert_eq!(eng.hidden_bands(), &[true, true, true, true, true]);
    assert!(!eng.finished_slides()[0], "End must remain playable after Tick2 early-lift MISS");

    // 3b. Hold Start, drift off-lane so Tick1 times out MISS at 2.25s -> must unbind bound_pointer,
    //     stop any_hold_active, and hide [Start..Tick1] & [Tick1..Tick2] while keeping [Tick2..End] visible!
    eng.reset_for_start(0.0);
    let a = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a, 1.0, 20, TouchPhase::Down, lane_x(vp, 1.0), y)], a, 1.0, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active);
    let a = anchor_at(1.8, 1.0);
    eng.step(&[make_touch(a, 1.8, 20, TouchPhase::Move, lane_x(vp, 0.0), y)], a, 1.8, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active);
    // Expire Tick1 (2.0 + 0.20 = 2.20 -> 2.25s)
    let a = anchor_at(2.25, 1.0);
    eng.step(&[], a, 2.25, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1);
    assert!(!eng.snapshot().any_hold_active, "Tick timeout MISS must unbind pointer and stop hold");
    assert_eq!(
        eng.hidden_bands(),
        &[true, true, true, true, false],
        "Tick1 timeout MISS hides [Start..Tick1] and [Tick1..Tick2], keeping [Tick2..End] alive"
    );
}


#[test]
fn issue19_empty_lane_tap_stage_sfx_bounds_mirror_and_no_double_trigger() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":60},
            {"type":"Single","beat":1,"lane":2}
        ]"#,
    )
    .expect("parse chart");
    let chart = Arc::new(compile_chart(&parsed, CompileOptions::default()));
    let vp = viewport_1334();
    let y = vp.surface_h * 0.78;

    let mut engine = JudgeEngine::new(JudgeConfig::default());
    engine.load_chart(Some(Arc::clone(&chart)));
    let mut audio = Vec::new();

    // 1. Out-of-bounds horizontal touches (`touch_lane < -0.5` or `>= 6.5`) and top HUD Y must be ignored.
    let a0 = anchor_at(0.1, 1.0);
    let mut vp_mirrored = vp;
    vp_mirrored.mirror = true;
    engine.step(
        &[
            make_touch(a0, 0.1, 1, TouchPhase::Down, lane_x(vp_mirrored, -0.6), y),
            make_touch(a0, 0.1, 2, TouchPhase::Down, lane_x(vp_mirrored, 6.55), y),
            make_touch(a0, 0.1, 3, TouchPhase::Down, lane_x(vp_mirrored, 3.0), vp_mirrored.valid_min_y() - 10.0),
        ],
        a0,
        0.1,
        vp_mirrored,
        &mut audio,
    );
    assert!(audio.is_empty(), "out-of-bounds or HUD touches must not trigger empty-tap SFX");
    assert_eq!(engine.snapshot().empty_taps().count(), 0);

    // 2. Empty tap on physical visual lane 1 while mirrored: `visual_lane` must remain 1 (no double mirror).
    let a1 = anchor_at(0.2, 1.0);
    engine.step(
        &[make_touch(a1, 0.2, 4, TouchPhase::Down, lane_x(vp_mirrored, 1.0), y)],
        a1,
        0.2,
        vp_mirrored,
        &mut audio,
    );
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].id, KeySoundId::Stage);
    let taps: Vec<_> = engine.snapshot().empty_taps().collect();
    assert_eq!(taps.len(), 1);
    assert_eq!(taps[0].visual_lane, 1);

    // 3. Pruned after retention window (`0.45s`).
    let a2 = anchor_at(0.75, 1.0);
    engine.step(&[], a2, 0.75, vp_mirrored, &mut audio);
    assert_eq!(engine.snapshot().empty_taps().count(), 0);

    // 4. Consumed note tap (chart lane 2 mirrored -> visual lane 4) must NOT also emit Stage SFX or EmptyTapEvent.
    let a3 = anchor_at(1.0, 1.0);
    engine.step(
        &[make_touch(a3, 1.0, 5, TouchPhase::Down, lane_x(vp_mirrored, 4.0), y)],
        a3,
        1.0,
        vp_mirrored,
        &mut audio,
    );
    assert_eq!(audio.len(), 1, "consumed note tap must emit only the note key sound");
    assert_eq!(audio[0].id, KeySoundId::Tap);
    assert_eq!(engine.snapshot().empty_taps().count(), 0);
}


fn paused_anchor_at(song_sec: f64, rate: f64) -> ClockAnchor {
    let mut a = anchor_at(song_sec, rate);
    a.is_playing = false;
    a
}

#[test]
fn issue22_pause_and_resume_rebinds_held_slide_end_and_end_flick() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":60},
            {"type":"Slide","connections":[
                {"beat":1,"lane":1},
                {"beat":3,"lane":3},
                {"beat":5,"lane":5,"flick":true}
            ]}
        ]"#,
    )
    .expect("parse chart");
    let chart = Arc::new(compile_chart(&parsed, CompileOptions::default()));
    let vp = viewport_1334();
    let y = vp.surface_h * 0.78;
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let mut audio = Vec::new();

    // Hit Start at t=1.0 on lane 1 with pointer 1.
    let a1 = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a1, 1.0, 1, TouchPhase::Down, lane_x(vp, 1.0), y)], a1, 1.0, vp, &mut audio);
    assert_eq!(eng.session_result().perfect, 1);
    assert!(eng.snapshot().any_hold_active);

    // Pause at t=2.0 (mid-band, interpolated lane = 2.0). Simulate repeated on_pause() (e.g. DetachSurface).
    eng.on_pause();
    eng.on_pause();
    assert!(!eng.snapshot().any_hold_active);

    // During 3-2-1 countdown (is_playing == false), player pre-places finger 9 on lane 2.0.
    // Must not trigger empty-tap Stage SFX or judge anything while paused.
    let ap = paused_anchor_at(2.0, 1.0);
    eng.step(
        &[make_touch(ap, 2.0, 9, TouchPhase::Down, lane_x(vp, 2.0), y)],
        ap,
        2.0,
        vp,
        &mut audio,
    );
    assert!(audio.is_empty(), "pre-hold during countdown must not emit Stage SFX");
    assert_eq!(eng.snapshot().empty_taps().count(), 0);

    // Resume at t=2.0: finger 9 is already on lane 2.0 -> must seamlessly rebind!
    let a2 = anchor_at(2.0, 1.0);
    eng.step(&[], a2, 2.0, vp, &mut audio);
    assert!(eng.snapshot().any_hold_active, "slide must immediately resume hold glow and SFX");
    assert_eq!(eng.session_result().miss, 0);

    // Move finger 9 to lane 3.0 for Tick at t=3.0 -> PERFECT.
    let a3 = anchor_at(3.0, 1.0);
    eng.step(
        &[make_touch(a3, 3.0, 9, TouchPhase::Move, lane_x(vp, 3.0), y)],
        a3,
        3.0,
        vp,
        &mut audio,
    );
    assert_eq!(eng.session_result().perfect, 2);

    // Move to lane 5.0 at t=5.0, then flick right -> EndFlick PERFECT!
    let a5 = anchor_at(5.0, 1.0);
    eng.step(
        &[make_touch(a5, 5.0, 9, TouchPhase::Move, lane_x(vp, 5.0), y)],
        a5,
        5.0,
        vp,
        &mut audio,
    );
    let a5b = anchor_at(5.04, 1.0);
    eng.step(
        &[make_touch(a5b, 5.04, 9, TouchPhase::Move, lane_x(vp, 5.5), y)],
        a5b,
        5.04,
        vp,
        &mut audio,
    );
    assert_eq!(eng.session_result().perfect, 3);
    assert_eq!(eng.session_result().miss, 0);
}

#[test]
fn issue22_resume_without_holding_breaks_slide_immediately_no_free_hold() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":60},
            {"type":"Slide","connections":[
                {"beat":1,"lane":2},
                {"beat":3,"lane":2},
                {"beat":5,"lane":2}
            ]}
        ]"#,
    )
    .expect("parse chart");
    let chart = Arc::new(compile_chart(&parsed, CompileOptions::default()));
    let vp = viewport_1334();
    let y = vp.surface_h * 0.78;
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let mut audio = Vec::new();

    // Hit Start at t=1.0.
    let a1 = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a1, 1.0, 1, TouchPhase::Down, lane_x(vp, 2.0), y)], a1, 1.0, vp, &mut audio);
    assert_eq!(eng.session_result().perfect, 1);

    // Pause at t=1.5, resume at t=1.5 WITHOUT holding finger on lane 2.
    eng.on_pause();
    let a_res = anchor_at(1.5, 1.0);
    eng.step(&[], a_res, 1.5, vp, &mut audio);

    // Scheme B1: immediate early-release MISS on Tick (t=3.0) and bands [Start..Tick] + [Tick..End] hidden.
    assert_eq!(eng.session_result().miss, 1, "resuming without holding must immediately break slide");
    assert!(!eng.snapshot().any_hold_active);
    assert_eq!(eng.hidden_bands(), &[true, true]);

    // End node at t=5.0 remains independently playable per ADR-0002 §3.1(3).
    let a_end = anchor_at(5.0, 1.0);
    eng.step(
        &[make_touch(a_end, 5.0, 2, TouchPhase::Up, lane_x(vp, 2.0), y)],
        a_end,
        5.0,
        vp,
        &mut audio,
    );
    assert_eq!(eng.session_result().perfect, 2);
    assert_eq!(eng.session_result().miss, 1);
}

#[test]
fn issue22_normal_dropped_slide_does_not_gain_paused_hold_privilege() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":60},
            {"type":"Slide","connections":[
                {"beat":1,"lane":3},
                {"beat":4,"lane":3}
            ]}
        ]"#,
    )
    .expect("parse chart");
    let chart = Arc::new(compile_chart(&parsed, CompileOptions::default()));
    let vp = viewport_1334();
    let y = vp.surface_h * 0.78;
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let mut audio = Vec::new();

    // Miss Start (let it expire at t=1.2).
    let a_miss = anchor_at(1.2, 1.0);
    eng.step(&[], a_miss, 1.2, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 1);

    // Pause and pre-hold lane 3, then resume at t=2.0 -> must NOT rebind mid-band!
    eng.on_pause();
    let ap = paused_anchor_at(2.0, 1.0);
    eng.step(&[make_touch(ap, 2.0, 5, TouchPhase::Down, lane_x(vp, 3.0), y)], ap, 2.0, vp, &mut audio);
    let a_res = anchor_at(2.0, 1.0);
    eng.step(&[], a_res, 2.0, vp, &mut audio);

    assert!(!eng.snapshot().any_hold_active, "dropped slide must not rebind on resume");
    assert_eq!(eng.session_result().miss, 1, "must not add extra MISS for an already-unbound slide");
}

#[test]
fn issue22_parallel_dual_slides_pause_and_resume_assign_nearest_fingers() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":60},
            {"type":"Slide","connections":[{"beat":1,"lane":1},{"beat":4,"lane":1}]},
            {"type":"Slide","connections":[{"beat":1,"lane":5},{"beat":4,"lane":5}]}
        ]"#,
    )
    .expect("parse chart");
    let chart = Arc::new(compile_chart(&parsed, CompileOptions::default()));
    let vp = viewport_1334();
    let y = vp.surface_h * 0.78;
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let mut audio = Vec::new();

    let a1 = anchor_at(1.0, 1.0);
    eng.step(
        &[
            make_touch(a1, 1.0, 1, TouchPhase::Down, lane_x(vp, 1.0), y),
            make_touch(a1, 1.0, 2, TouchPhase::Down, lane_x(vp, 5.0), y),
        ],
        a1,
        1.0,
        vp,
        &mut audio,
    );
    assert_eq!(eng.session_result().perfect, 2);

    eng.on_pause();
    let ap = paused_anchor_at(2.0, 1.0);
    eng.step(
        &[
            make_touch(ap, 2.0, 10, TouchPhase::Down, lane_x(vp, 5.0), y),
            make_touch(ap, 2.0, 11, TouchPhase::Down, lane_x(vp, 1.0), y),
        ],
        ap,
        2.0,
        vp,
        &mut audio,
    );
    let a2 = anchor_at(2.0, 1.0);
    eng.step(&[], a2, 2.0, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 0);
    assert_eq!(eng.snapshot().active_holds().count(), 2);

    let a4 = anchor_at(4.0, 1.0);
    eng.step(
        &[
            make_touch(a4, 4.0, 10, TouchPhase::Up, lane_x(vp, 5.0), y),
            make_touch(a4, 4.0, 11, TouchPhase::Up, lane_x(vp, 1.0), y),
        ],
        a4,
        4.0,
        vp,
        &mut audio,
    );
    assert_eq!(eng.session_result().perfect, 4);
    assert_eq!(eng.session_result().miss, 0);
}

#[test]
fn issue22_pause_in_late_end_window_rebinds_using_end_node_lane_fallback() {
    let parsed = parse_chart_json(
        r#"[
            {"type":"BPM","beat":0,"bpm":60},
            {"type":"Slide","connections":[
                {"beat":1,"lane":1},
                {"beat":2,"lane":3}
            ]}
        ]"#,
    )
    .expect("parse chart");
    let chart = Arc::new(compile_chart(&parsed, CompileOptions::default()));
    let vp = viewport_1334();
    let y = vp.surface_h * 0.78;
    let mut eng = JudgeEngine::new(JudgeConfig::default());
    eng.load_chart(Some(chart));
    let mut audio = Vec::new();

    let a1 = anchor_at(1.0, 1.0);
    eng.step(&[make_touch(a1, 1.0, 1, TouchPhase::Down, lane_x(vp, 1.0), y)], a1, 1.0, vp, &mut audio);
    // Pause at t=2.05 (50ms past End at t=2.0, still inside +200ms non-straight late window).
    eng.on_pause();
    let ap = paused_anchor_at(2.05, 1.0);
    eng.step(&[make_touch(ap, 2.05, 7, TouchPhase::Down, lane_x(vp, 3.0), y)], ap, 2.05, vp, &mut audio);

    let a2 = anchor_at(2.05, 1.0);
    eng.step(&[], a2, 2.05, vp, &mut audio);
    assert_eq!(eng.session_result().miss, 0);
    assert!(eng.snapshot().any_hold_active);

    let a3 = anchor_at(2.10, 1.0);
    eng.step(&[make_touch(a3, 2.10, 7, TouchPhase::Up, lane_x(vp, 3.0), y)], a3, 2.10, vp, &mut audio);
    assert_eq!(eng.session_result().perfect, 2);
}

#[test]
fn issue23_judge_emits_unit_gain_for_simultaneous_notes_empty_taps_and_misses() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "Single", "beat": 2, "lane": 0 },
        { "type": "Single", "beat": 4, "lane": 2 },
        { "type": "Single", "beat": 4, "lane": 4, "flick": true },
        { "type": "Single", "beat": 4, "lane": 6, "skill": true }
    ]"#;
    let chart = Arc::new(compile_chart(&parse_chart_json(json).unwrap(), CompileOptions::default()));
    let vp = viewport_1334();
    let y = 560.0;
    let mut engine = JudgeEngine::new(JudgeConfig::default());
    engine.load_chart(Some(Arc::clone(&chart)));
    let mut audio = Vec::new();

    // 1. Multi-finger empty-lane taps in the same step must all emit gain = 1.0.
    let a0 = anchor_at(0.2, 1.0);
    engine.step(
        &[
            make_touch(a0, 0.2, 1, TouchPhase::Down, lane_x(vp, 0.0), y),
            make_touch(a0, 0.2, 2, TouchPhase::Down, lane_x(vp, 3.0), y),
            make_touch(a0, 0.2, 3, TouchPhase::Down, lane_x(vp, 6.0), y),
        ],
        a0,
        0.2,
        vp,
        &mut audio,
    );
    assert_eq!(audio.len(), 3);
    for ev in &audio {
        assert_eq!(ev.id, KeySoundId::Stage);
        assert!(
            (ev.gain - 1.0).abs() < 1e-6,
            "expected unscaled gain 1.0 for Stage, got {}",
            ev.gain
        );
    }

    // 2. Simultaneous chord (Tap + Skill + empty Stage) + overdue Miss (note 0 at 1.0s)
    // in the same step must all emit unscaled gain = 1.0 (AudioMixer normalizes once).
    let a1 = anchor_at(2.0, 1.0);
    engine.step(
        &[
            make_touch(a1, 2.0, 10, TouchPhase::Down, lane_x(vp, 2.0), y),
            make_touch(a1, 2.0, 11, TouchPhase::Down, lane_x(vp, 6.0), y),
            make_touch(a1, 2.0, 12, TouchPhase::Down, lane_x(vp, 0.0), y),
        ],
        a1,
        2.0,
        vp,
        &mut audio,
    );
    assert!(audio.iter().any(|e| e.id == KeySoundId::Tap));
    assert!(audio.iter().any(|e| e.id == KeySoundId::Skill));
    assert!(audio.iter().any(|e| e.id == KeySoundId::Stage));
    assert!(audio.iter().any(|e| e.id == KeySoundId::Miss));
    assert!(audio.len() >= 4, "expected Tap + Skill + Stage + Miss, got {audio:?}");
    for ev in &audio {
        assert!(
            (ev.gain - 1.0).abs() < 1e-6,
            "expected unscaled gain 1.0 for {:?}, got {}",
            ev.id,
            ev.gain
        );
    }
}
