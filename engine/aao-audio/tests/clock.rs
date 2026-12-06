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
