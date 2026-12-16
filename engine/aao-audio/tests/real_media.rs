//! Real-material verification for ticket 03 scope 5:
//! - real bundled keysound pack (`skin00` etc.) decoded/resampled/registered;
//! - real Bestdori BGM decoded and mixed with real key sounds;
//! - pack switching while BGM/clock keep running.
//!
//! Assets live under the gitignored `.local-assets/` directory (dev-only). CI without assets
//! skips these tests; run with `AAO_REQUIRE_REAL_MEDIA=1` during acceptance to make missing
//! assets a hard failure.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aao_audio::{
    AudioBuffer, AudioCommand, AudioEngine, AudioMixer, ClockAnchorSlot, KeySoundId,
    create_mixer_channels, decode_audio_file, decode_slide_hold_loop_file,
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("engine/aao-audio must live two levels below the repo root")
        .to_path_buf()
}

fn require_real_media() -> bool {
    std::env::var("AAO_REQUIRE_REAL_MEDIA")
        .map(|value| value == "1")
        .unwrap_or(false)
}

fn keysound_dir() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("AAO_TEST_KEYSOUND_DIR") {
        let path = PathBuf::from(path);
        return path.is_dir().then_some(path);
    }
    let path = repo_root().join(".local-assets/packs/bundled/aao-packs/keysound/skin00");
    path.is_dir().then_some(path)
}

fn bgm_file() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("AAO_TEST_BGM") {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let dir = repo_root().join(".local-assets/test-media/bgm");
    let mut candidates: Vec<PathBuf> = fs::read_dir(&dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "mp3" | "ogg" | "wav"))
                .unwrap_or(false)
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

fn asset_or_skip(path: Option<PathBuf>, label: &str) -> Option<PathBuf> {
    match path {
        Some(path) => Some(path),
        None if require_real_media() => {
            panic!(
                "{label} missing (set AAO_TEST_KEYSOUND_DIR / AAO_TEST_BGM or run the dev fetch scripts)"
            )
        }
        None => {
            eprintln!("[skip] {label} not found under .local-assets/");
            None
        }
    }
}

fn peak(buffer: &AudioBuffer) -> f32 {
    buffer
        .samples()
        .iter()
        .fold(0.0f32, |max, &s| max.max(s.abs()))
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt()
}

fn key_sound_files(dir: &Path) -> Vec<(KeySoundId, PathBuf)> {
    vec![
        (KeySoundId::Tap, dir.join("perfect.mp3")),
        (KeySoundId::Slide, dir.join("perfect.mp3")),
        (KeySoundId::Flick, dir.join("flick.mp3")),
        (
            KeySoundId::Skill,
            dir.join("shared/SE_RHYTHM_TAP_SKILL.mp3"),
        ),
        (
            KeySoundId::Directional1,
            dir.join("shared/directional_fl.mp3"),
        ),
        (
            KeySoundId::Directional2,
            dir.join("shared/directional_fl_2.mp3"),
        ),
        (
            KeySoundId::Directional3,
            dir.join("shared/directional_fl_3.mp3"),
        ),
        (KeySoundId::Stage, dir.join("game_button.mp3")),
    ]
}

fn push_key_sounds(tx: &mut rtrb::Producer<AudioCommand>, dir: &Path) -> usize {
    let mut count = 0;
    for (id, path) in key_sound_files(dir) {
        let buffer = decode_audio_file(&path, 48_000)
            .unwrap_or_else(|err| panic!("failed to decode {}: {err}", path.display()));
        tx.push(AudioCommand::SwapKeySound {
            id,
            buffer: Some(buffer),
        })
        .expect("command queue must have room");
        count += 1;
    }
    count
}

#[test]
fn real_key_sound_loads_through_engine_entry() {
    let Some(dir) = asset_or_skip(keysound_dir(), "real keysound pack (skin00)") else {
        return;
    };
    let path = dir.join("perfect.mp3");

    let mut engine = AudioEngine::new();
    engine
        .load_key_sound_file(KeySoundId::Tap, &path)
        .expect("AudioEngine::load_key_sound_file must decode the real sample");
    engine.clear_key_sound(KeySoundId::Tap);

    // GREAT 判定音与长条循环音由 fetch-keysounds 补齐；缺失时跳过对应断言。
    let great = dir.join("great.mp3");
    if great.exists() {
        engine
            .load_key_sound_file(KeySoundId::Great, &great)
            .expect("AudioEngine must decode the real GREAT sample");
        engine.clear_key_sound(KeySoundId::Great);
    }
    let hold = dir.join("SE_RHYTHM_TAP_LONG.mp3");
    if hold.exists() {
        engine
            .load_slide_hold_loop_file(&hold)
            .expect("AudioEngine must decode the real hold-loop sample");
        engine.clear_slide_hold_loop();
    }
}

#[test]
fn real_keysound_pack_decodes_resamples_and_mixes_all_slots() {
    let Some(dir) = asset_or_skip(keysound_dir(), "real keysound pack (skin00)") else {
        return;
    };

    // Real skin00 `perfect.mp3` is 44.1 kHz; decoding at 0 reports the source rate and
    // decoding at 48 kHz exercises the load-time resampler with real material.
    let perfect = dir.join("perfect.mp3");
    let native = decode_audio_file(&perfect, 0).expect("decode real perfect.mp3 at source rate");
    let resampled = decode_audio_file(&perfect, 48_000).expect("decode real perfect.mp3 at 48k");
    assert_eq!(
        native.sample_rate(),
        44_100,
        "expected real skin00 perfect.mp3 to be 44.1 kHz"
    );
    assert_eq!(resampled.sample_rate(), 48_000);
    let expected_frames = (native.frame_count() as f64 * 48_000.0 / 44_100.0).round() as usize;
    assert!(
        resampled.frame_count().abs_diff(expected_frames) <= 1,
        "unexpected resampled frame count: {} vs {expected_frames}",
        resampled.frame_count()
    );
    assert!(
        peak(&resampled) > 0.05,
        "real key sound decoded to near-silence: peak {}",
        peak(&resampled)
    );

    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut tx, rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 32);
    let mut mixer = AudioMixer::new(48_000, rx, reclaim_tx, anchor);
    let loaded = push_key_sounds(&mut tx, &dir);
    assert_eq!(loaded, 8, "all 7 required + stage key-sound samples must load");

    // Miss is optional in real packs: triggering without a registered sample must stay silent
    // and never panic.
    for id in KeySoundId::ALL {
        tx.push(AudioCommand::TriggerKeySound { id, gain: 1.0 })
            .unwrap();
    }

    let mut out = vec![0.0f32; 48_000 * 2];
    mixer.render(&mut out, 1_000_000_000, 0.010);
    assert!(out.iter().all(|sample| sample.is_finite()));
    assert!(out.iter().all(|sample| (-1.0..=1.0).contains(sample)));
    assert!(
        rms(&out) > 1e-4,
        "real key sounds produced near-silence: rms {}",
        rms(&out)
    );
}

#[test]
fn real_bestdori_bgm_decodes_and_mixes_with_real_key_sounds() {
    let Some(bgm_path) = asset_or_skip(bgm_file(), "real Bestdori BGM") else {
        return;
    };

    let native = decode_audio_file(&bgm_path, 0).expect("decode real BGM at source rate");
    let bgm = decode_audio_file(&bgm_path, 48_000).expect("decode real BGM at 48k");
    assert_eq!(bgm.sample_rate(), 48_000);
    assert!(
        bgm.duration_sec() > 60.0,
        "real BGM is unexpectedly short: {:.1}s",
        bgm.duration_sec()
    );
    assert!(
        peak(&bgm) > 0.02,
        "real BGM decoded to near-silence: peak {}",
        peak(&bgm)
    );
    eprintln!(
        "real BGM: {} Hz source, {:.1}s, peak {:.3}",
        native.sample_rate(),
        bgm.duration_sec(),
        peak(&bgm)
    );

    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut tx, rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(64, 32);
    let mut mixer = AudioMixer::new(48_000, rx, reclaim_tx, Arc::clone(&anchor));

    tx.push(AudioCommand::SwapBgm(Some(bgm))).unwrap();
    tx.push(AudioCommand::Seek {
        song_time_sec: 15.0,
        bgm_gate_sec: None,
    })
    .unwrap();
    tx.push(AudioCommand::Play).unwrap();

    if let Some(dir) = keysound_dir() {
        push_key_sounds(&mut tx, &dir);
    }

    let mut out = vec![0.0f32; 24_000 * 2];
    mixer.render(&mut out, 2_000_000_000, 0.010);
    assert!(out.iter().all(|sample| sample.is_finite()));
    assert!(out.iter().all(|sample| (-1.0..=1.0).contains(sample)));
    assert!(
        rms(&out) > 1e-4,
        "real BGM mix produced near-silence: rms {}",
        rms(&out)
    );
    let anchor_value = anchor.read();
    assert!(anchor_value.is_playing);
    // The anchor is published at the start of the callback quantum: 15.0s minus 10ms latency.
    assert!((anchor_value.raw_audio_time_sec - 14.99).abs() < 1e-3);

    for id in KeySoundId::ALL {
        tx.push(AudioCommand::TriggerKeySound { id, gain: 1.0 })
            .unwrap();
    }
    let mut keys = vec![0.0f32; 24_000 * 2];
    mixer.render(&mut keys, 2_500_000_000, 0.010);
    assert!(keys.iter().all(|sample| sample.is_finite()));
    assert!(keys.iter().all(|sample| (-1.0..=1.0).contains(sample)));
}

#[test]
fn real_pack_switch_while_bgm_plays_keeps_clock_and_bgm_continuous() {
    let Some(bgm_path) = asset_or_skip(bgm_file(), "real Bestdori BGM") else {
        return;
    };
    let Some(skin00) = asset_or_skip(keysound_dir(), "real keysound pack (skin00)") else {
        return;
    };
    let skin01 = skin00
        .parent()
        .expect("keysound category dir")
        .join("skin01");
    if !skin01.is_dir() {
        if require_real_media() {
            panic!("skin01 keysound pack missing next to skin00");
        }
        eprintln!("[skip] skin01 keysound pack not found");
        return;
    }

    let bgm = decode_audio_file(&bgm_path, 48_000).expect("decode real BGM");
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut tx, rx, reclaim_tx, mut reclaim_rx) = create_mixer_channels(128, 64);
    let mut mixer = AudioMixer::new(48_000, rx, reclaim_tx, Arc::clone(&anchor));

    tx.push(AudioCommand::SwapBgm(Some(bgm))).unwrap();
    tx.push(AudioCommand::Seek {
        song_time_sec: 20.0,
        bgm_gate_sec: None,
    })
    .unwrap();
    tx.push(AudioCommand::Play).unwrap();
    push_key_sounds(&mut tx, &skin00);

    // Render 0.25s with skin00 loaded and a voice in flight.
    tx.push(AudioCommand::TriggerKeySound {
        id: KeySoundId::Tap,
        gain: 1.0,
    })
    .unwrap();
    let mut before = vec![0.0f32; 12_000 * 2];
    mixer.render(&mut before, 3_000_000_000, 0.0);
    let anchor_before = anchor.read();
    assert!(anchor_before.is_playing);
    assert!(
        rms(&before) > 1e-4,
        "BGM must be audible before pack switch"
    );

    // Switch the whole keysound pack while BGM is playing; the mixer keeps its cursor/clock.
    push_key_sounds(&mut tx, &skin01);
    let mut after = vec![0.0f32; 12_000 * 2];
    mixer.render(&mut after, 3_250_000_000, 0.0);

    let anchor_after = anchor.read();
    assert!(anchor_after.is_playing);
    let delta = anchor_after.raw_audio_time_sec - anchor_before.raw_audio_time_sec;
    assert!(
        (delta - 0.25).abs() < 1e-3,
        "clock must advance continuously across pack switch, delta {delta}"
    );
    assert!(
        rms(&after) > 1e-4,
        "BGM must keep playing across pack switch, rms {}",
        rms(&after)
    );
    assert!(after.iter().all(|sample| sample.is_finite()));
    assert!(after.iter().all(|sample| (-1.0..=1.0).contains(sample)));

    // Old skin00 buffers are retired through the lock-free reclaim queue, never freed on RT.
    let mut retired = 0usize;
    while reclaim_rx.pop().is_ok() {
        retired += 1;
    }
    assert!(
        retired >= 7,
        "expected >=7 retired key-sound buffers after pack switch, got {retired}"
    );

    // The new pack remains usable for subsequent hits.
    tx.push(AudioCommand::TriggerKeySound {
        id: KeySoundId::Flick,
        gain: 1.0,
    })
    .unwrap();
    let mut tail = vec![0.0f32; 12_000 * 2];
    mixer.render(&mut tail, 3_500_000_000, 0.0);
    assert!(rms(&tail) > 1e-4);
}


#[test]
fn real_slide_hold_loop_has_no_gap_at_wrap_boundary() {
    let Some(skin00) = asset_or_skip(keysound_dir(), "real keysound pack (skin00)") else {
        return;
    };
    let hold_path = skin00.join("SE_RHYTHM_TAP_LONG.mp3");
    if !hold_path.exists() {
        if require_real_media() {
            panic!("SE_RHYTHM_TAP_LONG.mp3 missing");
        }
        eprintln!("[skip] SE_RHYTHM_TAP_LONG.mp3 not found");
        return;
    }

    let raw = decode_audio_file(&hold_path, 48_000).expect("decode raw hold");
    let seamless = decode_slide_hold_loop_file(&hold_path, 48_000).expect("decode seamless hold");

    let chunk_rms = |buf: &AudioBuffer, start_f: usize, len_f: usize| -> f64 {
        let mut sum = 0.0f64;
        let end_f = (start_f + len_f).min(buf.frame_count());
        let cnt = (end_f.saturating_sub(start_f)) * 2;
        if cnt == 0 {
            return 0.0;
        }
        for f in start_f..end_f {
            let (l, r) = buf.frame(f);
            sum += f64::from(l) * f64::from(l) + f64::from(r) * f64::from(r);
        }
        (sum / cnt as f64).sqrt()
    };

    let head_raw = chunk_rms(&raw, 0, 960);
    let tail_raw = chunk_rms(&raw, raw.frame_count().saturating_sub(960), 960);
    let head_new = chunk_rms(&seamless, 0, 480);
    let tail_new = chunk_rms(&seamless, seamless.frame_count().saturating_sub(480), 480);
    let body_rms = chunk_rms(&seamless, seamless.frame_count() / 3, seamless.frame_count() / 3);
    eprintln!(
        "HOLD skin00: raw={}f (head20ms={:.5}, tail20ms={:.5}), seamless={}f (head10ms={:.5}, tail10ms={:.5}, body={:.5})",
        raw.frame_count(), head_raw, tail_raw,
        seamless.frame_count(), head_new, tail_new, body_rms
    );

    assert!(
        head_new > body_rms * 0.25 && tail_new > body_rms * 0.25,
        "seamless hold loop edges must stay audible (head={head_new:.5}, tail={tail_new:.5}, body={body_rms:.5})"
    );

    // Render 2.5 repetitions through AudioMixer and check 10ms RMS across the wrap boundary.
    let anchor = Arc::new(ClockAnchorSlot::new());
    let (mut tx, rx, reclaim_tx, _reclaim_rx) = create_mixer_channels(16, 8);
    let mut mixer = AudioMixer::new(48_000, rx, reclaim_tx, anchor);
    tx.push(AudioCommand::SwapSlideHoldLoop(Some(Arc::clone(&seamless)))).unwrap();
    tx.push(AudioCommand::SetSlideHoldLoop { active: true }).unwrap();

    let total_frames = seamless.frame_count() * 2 + 4800;
    let mut out = vec![0.0f32; total_frames * 2];
    mixer.render(&mut out, 1_000_000_000, 0.0);

    // Check every 10ms window after fade-in (t >= 20ms) for any silence dip.
    let win = 480usize;
    let mut min_win_rms = f64::MAX;
    for start in (960..total_frames - win).step_by(win) {
        let mut s = 0.0f64;
        for f in start..start + win {
            let l = f64::from(out[f * 2]);
            let r = f64::from(out[f * 2 + 1]);
            s += l * l + r * r;
        }
        let w_rms = (s / (win * 2) as f64).sqrt();
        if w_rms < min_win_rms {
            min_win_rms = w_rms;
        }
    }
    eprintln!("HOLD mixer min 10ms RMS across 2 wraps: {min_win_rms:.5} (body={body_rms:.5})");
    assert!(
        min_win_rms > body_rms * 0.55,
        "unexpected gap/dip in continuous hold playback: min_10ms_rms={min_win_rms:.5} vs body={body_rms:.5}"
    );
}
