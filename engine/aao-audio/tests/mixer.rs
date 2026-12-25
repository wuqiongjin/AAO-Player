use aao_audio::{
    AudioBuffer, AudioCommand, AudioMixer, ClockAnchorSlot, KeySoundId, PlaybackRateMode,
    create_mixer_channels, prepare_seamless_hold_loop,
};
use std::sync::Arc;

fn dc_buffer(sample_rate: u32, frames: usize, value: f32) -> Arc<AudioBuffer> {
    let mut samples = Vec::with_capacity(frames * 2);
    for _ in 0..frames {
        samples.push(value);
        samples.push(value);
    }
    Arc::new(AudioBuffer::from_stereo_interleaved(samples, sample_rate))
}

fn ramp_buffer(sample_rate: u32, frames: usize) -> Arc<AudioBuffer> {
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let v = (i as f32) / (frames as f32);
        samples.push(v);
        samples.push(v);
    }
    Arc::new(AudioBuffer::from_stereo_interleaved(samples, sample_rate))
}

#[test]
fn mixer_simultaneous_keysounds_apply_inv_sqrt_n_and_never_clip() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, _reclaim_tx, reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, _reclaim_tx, Arc::clone(&anchor));

    // Load constant 0.4 DC sample for 4 distinct key sound slots.
    for id in [
        KeySoundId::Tap,
        KeySoundId::Flick,
        KeySoundId::Skill,
        KeySoundId::Slide,
    ] {
        cmd_tx
            .push(AudioCommand::SwapKeySound {
                id,
                buffer: Some(dc_buffer(sr, 256, 0.4)),
            })
            .unwrap();
    }

    // Trigger 4 simultaneous key sounds in the same audio callback burst.
    for id in [
        KeySoundId::Tap,
        KeySoundId::Flick,
        KeySoundId::Skill,
        KeySoundId::Slide,
    ] {
        cmd_tx
            .push(AudioCommand::TriggerKeySound { id, gain: 1.0 })
            .unwrap();
    }

    let mut out = vec![0.0f32; 128 * 2];
    mixer.render(&mut out, 1_000_000_000, 0.010);

    // 4 * (0.4 / sqrt(4)) = 4 * 0.2 = 0.8 (below soft-clipper knee 0.95 -> exact 0.8).
    for &s in &out {
        assert!(
            (s - 0.8).abs() < 1e-4,
            "expected 0.8 via 1/sqrt(4), got {s}"
        );
    }

    // Now overload with 16 full-scale voices + loud BGM and verify strict [-1.0, 1.0] anti-clipping.
    cmd_tx
        .push(AudioCommand::SwapBgm(Some(dc_buffer(sr, 48_000, 1.0))))
        .unwrap();
    cmd_tx.push(AudioCommand::SetBgmVolume(2.0)).unwrap();
    cmd_tx.push(AudioCommand::SetSeVolume(2.0)).unwrap();
    cmd_tx.push(AudioCommand::Play).unwrap();
    for _ in 0..16 {
        cmd_tx
            .push(AudioCommand::TriggerKeySound {
                id: KeySoundId::Tap,
                gain: 2.0,
            })
            .unwrap();
    }

    let mut hot = vec![0.0f32; 128 * 2];
    mixer.render(&mut hot, 1_003_000_000, 0.010);
    for &s in &hot {
        assert!(
            s.is_finite() && (-1.0..=1.0).contains(&s),
            "clipped or NaN sample: {s}"
        );
        assert!(
            s > 0.95,
            "soft limiter should saturate smoothly near 1.0, got {s}"
        );
    }

    drop(reclaim_rx);
}

#[test]
fn mixer_bgm_seek_leading_silence_gate_pause_resume_and_varispeed_clock() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    // 10s BGM ramp (sample value = t / 10.0)
    cmd_tx
        .push(AudioCommand::SwapBgm(Some(ramp_buffer(sr, 480_000))))
        .unwrap();

    // Practice-mode mid-song seek: start at 5.0s with 0.5s leading silence window (seek to 4.5s, gate 5.0s).
    cmd_tx
        .push(AudioCommand::Seek {
            song_time_sec: 4.5,
            bgm_gate_sec: Some(5.0),
        })
        .unwrap();
    cmd_tx.push(AudioCommand::SetUserOffsetSec(0.050)).unwrap();
    cmd_tx.push(AudioCommand::Play).unwrap();

    // Render 0.25s (12,000 frames) -> still inside leading silence [4.5, 4.75) -> output must be 0.0.
    let mut buf = vec![0.0f32; 12_000 * 2];
    mixer.render(&mut buf, 1_000_000_000, 0.010);
    assert!(
        buf.iter().all(|&s| s == 0.0),
        "BGM must remain silent before bgm_gate_sec"
    );

    // Anchor at callback start (4.5s) minus 10ms output latency = 4.490s raw, minus 50ms offset = 4.440s song.
    let a0 = anchor.read();
    assert!(a0.is_playing);
    assert!((a0.raw_audio_time_sec - 4.490).abs() < 1e-6);
    assert!((a0.song_time_sec - 4.440).abs() < 1e-6);

    // Render another 0.50s (24,000 frames): crosses 5.0s exactly halfway through (frame 12,000).
    let mut cross = vec![0.0f32; 24_000 * 2];
    mixer.render(&mut cross, 1_250_000_000, 0.010);
    // Before gate (frame 0..11,999): silent.
    assert!(cross[..11_999 * 2].iter().all(|&s| s == 0.0));
    // After gate + 2ms micro-fade (~96 frames): ramp at t ≈ 5.1s -> value ≈ 0.51.
    let sample_at_5_1 = cross[(12_000 + 4_800) * 2];
    assert!(
        (sample_at_5_1 - 0.51).abs() < 0.01,
        "expected BGM ramp ~0.51 after crossing gate, got {sample_at_5_1}"
    );

    // Pause -> clock freezes and output is silent.
    cmd_tx.push(AudioCommand::Pause).unwrap();
    let mut paused_buf = vec![0.0f32; 480 * 2];
    mixer.render(&mut paused_buf, 1_750_000_000, 0.010);
    assert!(paused_buf.iter().all(|&s| s == 0.0));
    let a_paused = anchor.read();
    assert!(!a_paused.is_playing);
    assert!((a_paused.raw_audio_time_sec - 5.25).abs() < 1e-5);

    // Resume at 1.5x Varispeed for 1.0s of hardware time (48,000 frames) -> advances 1.5s of song time.
    cmd_tx
        .push(AudioCommand::SetRate {
            rate: 1.5,
            mode: PlaybackRateMode::Varispeed,
        })
        .unwrap();
    cmd_tx.push(AudioCommand::Play).unwrap();
    let mut fast = vec![0.0f32; 48_000 * 2];
    mixer.render(&mut fast, 2_000_000_000, 0.010);
    // Render 1 more frame to observe updated cursor anchor (5.25 + 1.5 = 6.75s).
    let mut probe = vec![0.0f32; 2];
    mixer.render(&mut probe, 3_000_000_000, 0.010);
    let a_after_fast = anchor.read();
    assert!((a_after_fast.playback_rate - 1.5).abs() < 1e-9);
    assert!((a_after_fast.raw_audio_time_sec - (6.75 - 0.015)).abs() < 1e-4);
}

#[test]
fn mixer_bgm_end_pauses_transport_and_play_restarts_from_zero() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    // 0.1s BGM，从 0.09s 开始播放，渲染 0.05s 必然越过结尾。
    cmd_tx
        .push(AudioCommand::SwapBgm(Some(dc_buffer(sr, 4_800, 0.5))))
        .unwrap();
    cmd_tx
        .push(AudioCommand::Seek {
            song_time_sec: 0.09,
            bgm_gate_sec: None,
        })
        .unwrap();
    cmd_tx.push(AudioCommand::Play).unwrap();

    let mut buf = vec![0.0f32; 2_400 * 2];
    mixer.render(&mut buf, 1_000_000_000, 0.0);

    // 再渲染 1 帧拿到新的 ClockAnchor：播完应自动暂停，且时钟钳制在音频时长。
    let mut probe = vec![0.0f32; 2];
    mixer.render(&mut probe, 1_050_000_000, 0.0);
    let ended = anchor.read();
    assert!(!ended.is_playing, "BGM end must auto-pause the transport");
    assert!(
        (ended.raw_audio_time_sec - 0.1).abs() < 1e-9,
        "clock must clamp to BGM duration, got {}",
        ended.raw_audio_time_sec
    );

    // 播完后再次 Play：从头重播，而不是停在结尾无声。
    cmd_tx.push(AudioCommand::Play).unwrap();
    let mut restart = vec![0.0f32; 96 * 2];
    mixer.render(&mut restart, 1_100_000_000, 0.0);
    let resumed = anchor.read();
    assert!(resumed.is_playing, "Play after end must resume playback");
    assert!(
        resumed.raw_audio_time_sec.abs() < 1e-9,
        "Play after end must restart from zero, got {}",
        resumed.raw_audio_time_sec
    );
    assert!(
        restart[0] > 0.4,
        "restarted BGM should be audible, got {}",
        restart[0]
    );
}

#[test]
fn mixer_slide_hold_loop_fades_and_keysound_disable_mutes_se_only() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    cmd_tx
        .push(AudioCommand::SwapSlideHoldLoop(Some(dc_buffer(
            sr, 256, 0.5,
        ))))
        .unwrap();
    cmd_tx
        .push(AudioCommand::SetSlideHoldLoop { active: true })
        .unwrap();

    // Render 20ms (960 frames) -> fades in over ~8ms (~384 frames), reaching steady 0.5.
    let mut fade_in = vec![0.0f32; 960 * 2];
    mixer.render(&mut fade_in, 1_000_000_000, 0.0);
    assert!(
        fade_in[0] < 0.05,
        "hold loop must fade in smoothly, got {}",
        fade_in[0]
    );
    assert!(
        (fade_in[900 * 2] - 0.5).abs() < 1e-4,
        "hold loop should reach steady 0.5, got {}",
        fade_in[900 * 2]
    );

    // Disable key sound -> both one-shots and slide hold loop are muted immediately.
    cmd_tx
        .push(AudioCommand::SetKeySoundEnabled(false))
        .unwrap();
    let mut muted = vec![0.0f32; 480 * 2];
    mixer.render(&mut muted, 1_020_000_000, 0.0);
    assert!(muted.iter().all(|&s| s == 0.0));

    // Re-enable and deactivate slide hold -> smoothly fades out to 0.
    cmd_tx.push(AudioCommand::SetKeySoundEnabled(true)).unwrap();
    cmd_tx
        .push(AudioCommand::SetSlideHoldLoop { active: false })
        .unwrap();
    let mut fade_out = vec![0.0f32; 960 * 2];
    mixer.render(&mut fade_out, 1_030_000_000, 0.0);
    assert!(fade_out[0] > 0.4, "fade-out should start from active gain");
    assert_eq!(
        fade_out[950 * 2],
        0.0,
        "fade-out should reach exact silence"
    );
}

#[test]
fn mixer_metronome_fires_on_beat_boundaries_and_reclaims_retired_bgm() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, mut reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    // 120 BPM = 0.5s per beat (24,000 frames per beat).
    cmd_tx
        .push(AudioCommand::SetMetronome {
            enabled: true,
            bpm: 120.0,
            beats_per_bar: 4,
        })
        .unwrap();

    // Render 1.2s (57,600 frames) in 240-frame bursts -> should hit beats at 0.0s, 0.5s, 1.0s.
    let mut full = vec![0.0f32; 57_600 * 2];
    let mut host_ns = 1_000_000_000u64;
    for chunk in full.as_chunks_mut::<480>().0 {
        mixer.render(chunk, host_ns, 0.010);
        host_ns += 5_000_000;
    }

    let peak_near = |frame: usize| -> f32 {
        let start = frame.saturating_sub(16);
        let end = (frame + 600).min(57_600);
        full[start * 2..end * 2]
            .iter()
            .fold(0.0f32, |m, &s| m.max(s.abs()))
    };
    assert!(peak_near(0) > 0.25, "beat 0 accent click missing");
    assert!(peak_near(24_000) > 0.15, "beat 1 click missing");
    assert!(peak_near(48_000) > 0.15, "beat 2 click missing");
    // Quiet between beats (around 0.25s = frame 12,000)
    assert!(
        peak_near(12_000) < 1e-4,
        "expected silence between metronome beats"
    );

    // Verify StopAndClearBgm returns old Arc<AudioBuffer> to reclaim_rx instead of dropping on RT thread.
    let bgm = dc_buffer(sr, 4_096, 0.25);
    let weak = Arc::downgrade(&bgm);
    cmd_tx.push(AudioCommand::SwapBgm(Some(bgm))).unwrap();
    let mut scratch = vec![0.0f32; 64 * 2];
    mixer.render(&mut scratch, host_ns, 0.010);
    assert!(weak.strong_count() == 1);

    cmd_tx.push(AudioCommand::StopAndClearBgm).unwrap();
    mixer.render(&mut scratch, host_ns + 2_000_000, 0.010);
    // Still alive inside reclaim_rx until control thread drains it!
    assert_eq!(weak.strong_count(), 1);
    let retired = reclaim_rx
        .pop()
        .expect("retired BGM must be sent to reclaim queue");
    drop(retired);
    assert_eq!(weak.strong_count(), 0);
}

#[test]
fn mixer_render_stereo_pairs_and_cross_burst_coincidence_normalization() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Tap,
            buffer: Some(dc_buffer(sr, 512, 0.4)),
        })
        .unwrap();
    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Flick,
            buffer: Some(dc_buffer(sr, 512, 0.4)),
        })
        .unwrap();

    // Burst 1 (48 frames = 1ms): 1 voice -> 0.4
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    let mut burst1 = [(0.0f32, 0.0f32); 48];
    mixer.render_stereo_pairs(&mut burst1, 1_000_000_000, 0.0);
    assert!((burst1[0].0 - 0.4).abs() < 1e-4);

    // Burst 2 (1ms later, still within 3ms coincidence window): second trigger sees total N=2
    // -> attenuated by 1/sqrt(2), so combined output = 0.4 + 0.4/sqrt(2) ≈ 0.6828 (not 0.8).
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Flick,
            gain: 1.0,
        })
        .unwrap();
    let mut burst2 = [(0.0f32, 0.0f32); 48];
    mixer.render_stereo_pairs(&mut burst2, 1_001_000_000, 0.0);
    let expected = 0.4 + 0.4 / 2.0f32.sqrt();
    assert!(
        (burst2[0].0 - expected).abs() < 1e-3,
        "expected cross-burst 1/sqrt(2) sum {expected}, got {}",
        burst2[0].0
    );
}


#[test]
fn prepare_seamless_hold_loop_strips_silence_and_crossfades_wrap() {
    let sr = 48_000u32;
    // Build a 40ms silent lead + 200ms 400Hz tone + 50ms silent tail.
    let lead = (sr as usize) * 40 / 1000;
    let body = (sr as usize) * 200 / 1000;
    let tail = (sr as usize) * 50 / 1000;
    let mut samples = vec![0.0f32; (lead + body + tail) * 2];
    for i in 0..body {
        let v = 0.5 * (std::f32::consts::TAU * 400.0 * (i as f32) / (sr as f32)).sin();
        samples[(lead + i) * 2] = v;
        samples[(lead + i) * 2 + 1] = v;
    }
    let raw = Arc::new(AudioBuffer::from_stereo_interleaved(samples, sr));
    let seamless = prepare_seamless_hold_loop(raw);

    // Leading/trailing silence (~90ms) + ~35ms crossfade must be removed.
    assert!(seamless.frame_count() < body);
    assert!(seamless.frame_count() > body / 2);

    // Every 5ms window across 2 wraps inside AudioMixer must stay well above silence.
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(16, 8);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, anchor);
    cmd_tx
        .push(AudioCommand::SwapSlideHoldLoop(Some(Arc::clone(&seamless))))
        .unwrap();
    cmd_tx
        .push(AudioCommand::SetSlideHoldLoop { active: true })
        .unwrap();

    let total = seamless.frame_count() * 2 + 2400;
    let mut out = vec![0.0f32; total * 2];
    mixer.render(&mut out, 1_000_000_000, 0.0);

    let win = 240usize;
    for start in (960..total - win).step_by(win) {
        let peak = out[start * 2..(start + win) * 2]
            .iter()
            .fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(
            peak > 0.15,
            "hold loop dipped near silence at frame {start}: peak={peak}"
        );
    }
}


#[test]
fn mixer_stage_key_sound_plays_when_loaded_and_is_silent_when_empty_or_muted() {
    let peak = |samples: &[f32]| samples.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut tx, rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(48_000, rx, reclaim_tx, anchor);

    // 1. Unloaded Stage slot must remain completely silent.
    tx.push(AudioCommand::TriggerKeySound {
        id: KeySoundId::Stage,
        gain: 1.0,
    })
    .unwrap();
    let mut out = vec![0.0f32; 2048 * 2];
    mixer.render(&mut out, 1_000_000, 0.0);
    assert_eq!(peak(&out), 0.0, "missing Stage sample must stay silent");

    // 2. Loaded Stage slot produces audible output.
    let buf = Arc::new(AudioBuffer::from_stereo_interleaved(vec![0.4; 4096 * 2], 48_000));
    tx.push(AudioCommand::SwapKeySound {
        id: KeySoundId::Stage,
        buffer: Some(buf),
    })
    .unwrap();
    tx.push(AudioCommand::TriggerKeySound {
        id: KeySoundId::Stage,
        gain: 1.0,
    })
    .unwrap();
    mixer.render(&mut out, 2_000_000, 0.0);
    assert!(peak(&out) > 0.1, "loaded Stage sample must be audible");

    // 3. Disabling key sounds mutes Stage SFX.
    tx.push(AudioCommand::SetKeySoundEnabled(false)).unwrap();
    tx.push(AudioCommand::TriggerKeySound {
        id: KeySoundId::Stage,
        gain: 1.0,
    })
    .unwrap();
    mixer.render(&mut out, 3_000_000, 0.0);
    assert_eq!(peak(&out), 0.0, "Stage SFX must mute when key sounds are disabled");

    // 4. Re-enabling key sounds with SE volume = 0 stays silent.
    tx.push(AudioCommand::SetKeySoundEnabled(true)).unwrap();
    tx.push(AudioCommand::SetSeVolume(0.0)).unwrap();
    tx.push(AudioCommand::TriggerKeySound {
        id: KeySoundId::Stage,
        gain: 1.0,
    })
    .unwrap();
    mixer.render(&mut out, 4_000_000, 0.0);
    assert_eq!(peak(&out), 0.0, "Stage SFX must mute when se_volume is 0");
}

#[test]
fn mixer_dedups_same_keysound_within_burst_and_window_and_ignores_unloaded_slots() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(128, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Tap,
            buffer: Some(dc_buffer(sr, 512, 0.4)),
        })
        .unwrap();
    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Stage,
            buffer: Some(dc_buffer(sr, 512, 0.4)),
        })
        .unwrap();
    // Leave KeySoundId::Miss unloaded (None) just like skin00..03 packs.

    // 1. 5x identical Stage in the same burst -> deduplicated to 1 voice at gain 1.0 (0.4).
    for _ in 0..5 {
        cmd_tx
            .push(AudioCommand::TriggerKeySound {
                id: KeySoundId::Stage,
                gain: 1.0,
            })
            .unwrap();
    }
    let mut out = vec![0.0f32; 256 * 2];
    mixer.render(&mut out, 1_000_000_000, 0.0);
    assert!(
        (out[0] - 0.4).abs() < 1e-4,
        "5x same-burst Stage should deduplicate to single voice 0.4, got {}",
        out[0]
    );

    // Advance past sample tail and window.
    let mut drain = vec![0.0f32; 1024 * 2];
    mixer.render(&mut drain, 1_010_000_000, 0.0);

    // 2. 1 loaded Tap + 3 unloaded Miss in the same burst -> Miss must not attenuate Tap.
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    for _ in 0..3 {
        cmd_tx
            .push(AudioCommand::TriggerKeySound {
                id: KeySoundId::Miss,
                gain: 1.0,
            })
            .unwrap();
    }
    mixer.render(&mut out, 1_040_000_000, 0.0);
    assert!(
        (out[0] - 0.4).abs() < 1e-4,
        "unloaded Miss slots must not attenuate Tap (expected 0.4), got {}",
        out[0]
    );

    // 3. Cross-burst (< 3ms): 3 unloaded Miss in burst 0 must not open a window or attenuate Tap in burst 1.
    mixer.render(&mut drain, 1_050_000_000, 0.0);
    let mut short_out = vec![0.0f32; 48 * 2]; // 1ms
    for _ in 0..3 {
        cmd_tx
            .push(AudioCommand::TriggerKeySound {
                id: KeySoundId::Miss,
                gain: 1.0,
            })
            .unwrap();
    }
    mixer.render(&mut short_out, 1_060_000_000, 0.0);
    assert_eq!(short_out[0], 0.0);

    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    mixer.render(&mut short_out, 1_061_000_000, 0.0);
    assert!(
        (short_out[0] - 0.4).abs() < 1e-4,
        "cross-burst unloaded Miss must not attenuate Tap (expected 0.4), got {}",
        short_out[0]
    );
}

#[test]
fn mixer_fixed_coincidence_window_does_not_extend_indefinitely_and_suppresses_cross_burst_dups() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(128, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    for id in [
        KeySoundId::Tap,
        KeySoundId::Flick,
        KeySoundId::Skill,
        KeySoundId::Directional1,
    ] {
        cmd_tx
            .push(AudioCommand::SwapKeySound {
                id,
                buffer: Some(dc_buffer(sr, 2048, 0.2)),
            })
            .unwrap();
    }

    // Use 0.2 DC so combined sums stay strictly below the 0.95 soft-limit knee.
    // 96 frames = 2ms at 48kHz (shorter than 3ms coincidence window).
    // t=0ms: Tap opens [0ms, 3ms) window -> gain 1.0 (0.2).
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    let mut b0 = vec![0.0f32; 96 * 2];
    mixer.render(&mut b0, 1_000_000_000, 0.0);
    assert!((b0[0] - 0.2).abs() < 1e-4, "b0 expected 0.2, got {}", b0[0]);

    // t=2ms: duplicate Tap inside window is suppressed; Flick is distinct -> +0.2/sqrt(2).
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Flick,
            gain: 1.0,
        })
        .unwrap();
    let mut b1 = vec![0.0f32; 96 * 2];
    mixer.render(&mut b1, 1_002_000_000, 0.0);
    let expected_mid = 0.2 + 0.2 / 2.0f32.sqrt();
    assert!(
        (b1[0] - expected_mid).abs() < 1e-4,
        "b1 expected {expected_mid} (dup Tap suppressed, Flick at 1/sqrt(2)), got {}",
        b1[0]
    );

    // t=4ms: original 3ms window MUST have expired (Flick at t=2ms must NOT extend it).
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Skill,
            gain: 1.0,
        })
        .unwrap();
    let mut b2 = vec![0.0f32; 96 * 2];
    mixer.render(&mut b2, 1_004_000_000, 0.0);
    let expected_b2 = expected_mid + 0.2;
    assert!(
        (b2[0] - expected_b2).abs() < 1e-4,
        "t=4ms Skill must NOT inherit extended window (expected {expected_b2}), got {}",
        b2[0]
    );

    // 4-slot distinct chord split across 2 adjacent 1ms bursts (48 frames < 3ms window):
    // Tap + Flick in burst 0 -> each 1/sqrt(2); Skill + Dir1 in burst 1 -> each 1/sqrt(4).
    let mut flush = vec![0.0f32; 4096 * 2];
    mixer.render(&mut flush, 1_020_000_000, 0.0);
    for id in [KeySoundId::Tap, KeySoundId::Flick] {
        cmd_tx
            .push(AudioCommand::TriggerKeySound { id, gain: 1.0 })
            .unwrap();
    }
    let mut c0 = vec![0.0f32; 48 * 2];
    mixer.render(&mut c0, 1_100_000_000, 0.0);
    let expected_c0 = 2.0 * (0.2 / 2.0f32.sqrt());
    assert!(
        (c0[0] - expected_c0).abs() < 1e-4,
        "c0 expected {expected_c0}, got {}",
        c0[0]
    );

    for id in [KeySoundId::Skill, KeySoundId::Directional1] {
        cmd_tx
            .push(AudioCommand::TriggerKeySound { id, gain: 1.0 })
            .unwrap();
    }
    let mut c1 = vec![0.0f32; 48 * 2];
    mixer.render(&mut c1, 1_101_000_000, 0.0);
    let expected_c1 = expected_c0 + 2.0 * (0.2 / 4.0f32.sqrt());
    assert!(
        (c1[0] - expected_c1).abs() < 1e-4,
        "c1 expected {expected_c1}, got {}",
        c1[0]
    );

    // 10 rapid Stage hits at 2ms intervals (short 64-frame buffer so each hit finishes before next).
    // Must stay at full gain 0.4 on every non-suppressed window and never decay toward 1/sqrt(10).
    mixer.render(&mut flush, 1_120_000_000, 0.0);
    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Stage,
            buffer: Some(dc_buffer(sr, 64, 0.4)),
        })
        .unwrap();
    for i in 0..10u64 {
        cmd_tx
            .push(AudioCommand::TriggerKeySound {
                id: KeySoundId::Stage,
                gain: 1.0,
            })
            .unwrap();
        let mut burst = vec![0.0f32; 96 * 2];
        mixer.render(&mut burst, 1_200_000_000 + i * 2_000_000, 0.0);
        if i % 2 == 0 {
            assert!(
                (burst[0] - 0.4).abs() < 1e-4,
                "hit #{i} should play at full gain 0.4, got {}",
                burst[0]
            );
        } else {
            assert!(
                burst[0].abs() < 1e-4,
                "hit #{i} inside 3ms window should be deduplicated, got {}",
                burst[0]
            );
        }
    }
}

#[test]
fn mixer_excludes_countdown_and_muted_triggers_from_coincidence_normalization() {
    let sr = 48_000u32;
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut cmd_tx, cmd_rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 16);
    let mut mixer = AudioMixer::new(sr, cmd_rx, reclaim_tx, Arc::clone(&anchor));

    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Tap,
            buffer: Some(dc_buffer(sr, 256, 0.4)),
        })
        .unwrap();
    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Countdown,
            buffer: Some(dc_buffer(sr, 256, 0.2)),
        })
        .unwrap();

    // Countdown + Tap in the same burst: neither should attenuate the other.
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Countdown,
            gain: 1.0,
        })
        .unwrap();
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    let mut out = vec![0.0f32; 96 * 2];
    mixer.render(&mut out, 1_000_000_000, 0.0);
    assert!(
        (out[0] - 0.6).abs() < 1e-4,
        "Countdown must not share coincidence normalization with Tap (expected 0.6), got {}",
        out[0]
    );

    // Flush past sample tail and window.
    let mut flush = vec![0.0f32; 1024 * 2];
    mixer.render(&mut flush, 1_010_000_000, 0.0);

    // Disabled Tap in burst 1 must not open a coincidence window or attenuate re-enabled Tap in burst 2.
    cmd_tx.push(AudioCommand::SetKeySoundEnabled(false)).unwrap();
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Tap,
            gain: 1.0,
        })
        .unwrap();
    cmd_tx
        .push(AudioCommand::SwapKeySound {
            id: KeySoundId::Flick,
            buffer: Some(dc_buffer(sr, 256, 0.4)),
        })
        .unwrap();
    mixer.render(&mut out, 1_020_000_000, 0.0);
    assert_eq!(out[0], 0.0);

    cmd_tx.push(AudioCommand::SetKeySoundEnabled(true)).unwrap();
    cmd_tx
        .push(AudioCommand::TriggerKeySound {
            id: KeySoundId::Flick,
            gain: 1.0,
        })
        .unwrap();
    mixer.render(&mut out, 1_022_000_000, 0.0);
    assert!(
        (out[0] - 0.4).abs() < 1e-4,
        "muted burst must not attenuate subsequent Flick (expected 0.4), got {}",
        out[0]
    );
}
