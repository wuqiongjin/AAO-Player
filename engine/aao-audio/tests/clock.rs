use aao_audio::{ClockAnchor, ClockAnchorSlot, SyntheticClock};

#[test]
fn clock_anchor_applies_compensation_offset_and_interpolates_host_time() {
    // Positive user_offset_sec (+80ms) compensates for later audio output:
    // song_time_sec = raw_audio_time_sec - user_offset_sec.
    let anchor = ClockAnchor::new(
        1_000_000_000, // host_time_ns = 1.0s
        10.0,          // raw_audio_time_sec = 10.0s
        1.0,           // playback_rate = 1.0x
        0.020,         // output_latency_sec = 20ms
        0.080,         // user_offset_sec = +80ms
        true,
        true,
    );

    assert!((anchor.song_time_sec - 9.920).abs() < 1e-9);
    // 50ms after anchor at 1.0x -> +0.050s
    let later = anchor.song_time_at_host_ns(1_050_000_000);
    assert!((later - 9.970).abs() < 1e-9);
    // 10ms BEFORE anchor (past hardware touch timestamp) -> -0.010s
    let earlier = anchor.song_time_at_host_ns(990_000_000);
    assert!((earlier - 9.910).abs() < 1e-9);
    // Raw audio time excludes user_offset_sec for calibration
    let raw_later = anchor.raw_audio_time_at_host_ns(1_050_000_000);
    assert!((raw_later - 10.050).abs() < 1e-9);
}

#[test]
fn clock_anchor_scales_interpolation_by_playback_rate_and_freezes_when_paused() {
    let playing = ClockAnchor::new(2_000_000_000, 5.0, 1.5, 0.010, 0.0, true, true);
    let at_100ms = playing.song_time_at_host_ns(2_100_000_000);
    assert!((at_100ms - 5.15).abs() < 1e-9);

    let paused = ClockAnchor::new(2_000_000_000, 5.0, 1.5, 0.010, 0.0, false, true);
    let paused_later = paused.song_time_at_host_ns(2_500_000_000);
    assert!((paused_later - 5.0).abs() < 1e-9);
}

#[test]
fn clock_anchor_slot_publishes_and_reads_lock_free_across_threads() {
    use std::sync::Arc;
    use std::thread;

    let slot = Arc::new(ClockAnchorSlot::new());
    let writer_slot = Arc::clone(&slot);
    let writer = thread::spawn(move || {
        for i in 1..=20_000u64 {
            let raw = i as f64 * 0.001;
            writer_slot.publish(ClockAnchor::new(
                i * 1_000_000,
                raw,
                1.0,
                0.012,
                0.050,
                true,
                true,
            ));
        }
    });

    let mut last_host_ns = 0u64;
    for _ in 0..20_000 {
        let a = slot.read();
        // Torn-read invariant: host_time_ns and raw_audio_time_sec must match each other.
        if a.host_time_ns > 0 {
            let expected_raw = (a.host_time_ns / 1_000_000) as f64 * 0.001;
            assert!(
                (a.raw_audio_time_sec - expected_raw).abs() < 1e-9,
                "torn read detected: host={} raw={}",
                a.host_time_ns,
                a.raw_audio_time_sec
            );
            assert!((a.song_time_sec - (expected_raw - 0.050)).abs() < 1e-9);
            assert!(a.host_time_ns >= last_host_ns);
            last_host_ns = a.host_time_ns;
        }
    }
    writer.join().unwrap();
}

#[test]
fn synthetic_clock_maintains_continuity_across_pause_resume_seek_and_rate() {
    let mut clk = SyntheticClock::new();
    clk.set_user_offset_sec(0.025);
    clk.seek(10.0, 1_000_000_000);
    clk.play(1_000_000_000);

    // Advance 500ms at 1.0x -> raw 10.5s, song 10.475s
    let a1 = clk.snapshot_at(1_500_000_000);
    assert!(!a1.hardware_backed);
    assert!(a1.is_playing);
    assert!((a1.raw_audio_time_sec - 10.5).abs() < 1e-9);
    assert!((a1.song_time_sec - 10.475).abs() < 1e-9);

    // Pause at 1.5s, stay paused until 3.0s
    clk.pause(1_500_000_000);
    let a2 = clk.snapshot_at(3_000_000_000);
    assert!(!a2.is_playing);
    assert!((a2.raw_audio_time_sec - 10.5).abs() < 1e-9);

    // Change rate to 0.5x and resume at 3.0s, query at 4.0s -> +0.5s raw = 11.0s
    clk.set_rate(0.5, 3_000_000_000);
    clk.play(3_000_000_000);
    let a3 = clk.snapshot_at(4_000_000_000);
    assert!((a3.raw_audio_time_sec - 11.0).abs() < 1e-9);
    assert!((a3.song_time_sec - 10.975).abs() < 1e-9);

    // Negative pre-roll seek
    clk.seek(-1.5, 4_000_000_000);
    let a4 = clk.snapshot_at(5_000_000_000); // +1.0s * 0.5x = +0.5s -> -1.0s
    assert!((a4.raw_audio_time_sec - (-1.0)).abs() < 1e-9);
}


#[test]
fn clock_anchor_slot_freezes_immediately_on_pause_and_guards_resume_until_fresh_publish() {
    let slot = ClockAnchorSlot::new();
    // Simulate active hardware playback at host=1.0s, raw=10.0s, user_offset=0.05s.
    slot.publish(ClockAnchor::new(
        1_000_000_000,
        10.0,
        1.0,
        0.010,
        0.050,
        true,
        true,
    ));

    // Pause at host=1.2s (projected raw = 10.2s, song = 10.15s) WITHOUT any further hardware publish
    // (simulates OS suspending iOS RemoteIO callback before AudioCommand::Pause is drained).
    slot.freeze_paused(1_200_000_000);
    let frozen = slot.read();
    assert!(!frozen.is_playing);
    assert!(frozen.hardware_backed);
    assert!((frozen.raw_audio_time_sec - 10.2).abs() < 1e-9);
    assert!((frozen.song_time_sec - 10.15).abs() < 1e-9);
    // 30 seconds later in background: must remain frozen at 10.15s, no extrapolation.
    assert!((frozen.song_time_at_host_ns(31_200_000_000) - 10.15).abs() < 1e-9);

    // Idempotent second freeze must NOT overwrite the frozen timestamp.
    slot.freeze_paused(31_200_000_000);
    assert!((slot.read().song_time_sec - 10.15).abs() < 1e-9);

    // Seek while paused updates frozen position immediately.
    slot.update_frozen_seek(4.0, 31_300_000_000);
    let sought = slot.read();
    assert!(!sought.is_playing);
    assert!((sought.raw_audio_time_sec - 4.0).abs() < 1e-9);
    assert!((sought.song_time_sec - 3.95).abs() < 1e-9);

    // Resume (unfreeze_for_play) BEFORE hardware callback publishes a fresh anchor:
    // must NOT expose the stale pre-suspend is_playing=true anchor (which would extrapolate +30s!).
    slot.unfreeze_for_play();
    let transitional = slot.read();
    assert!(!transitional.is_playing);
    assert!((transitional.song_time_at_host_ns(31_400_000_000) - 3.95).abs() < 1e-9);

    // Once RT audio callback drains Play and publishes a fresh anchor, normal playback resumes.
    slot.publish(ClockAnchor::new(
        31_405_000_000,
        4.0,
        1.0,
        0.010,
        0.050,
        true,
        true,
    ));
    let resumed = slot.read();
    assert!(resumed.is_playing);
    assert!((resumed.song_time_at_host_ns(31_505_000_000) - 4.05).abs() < 1e-9);
}
