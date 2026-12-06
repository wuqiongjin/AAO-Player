use std::f32::consts::TAU;
use std::thread;
use std::time::Duration;

use aao_audio::{AudioEngine, KeySoundId, PlaybackRateMode};

fn make_wav(sample_rate: u32, frames: usize) -> Vec<u8> {
    let data_bytes = (frames * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity((44 + data_bytes) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let s = ((TAU * 440.0 * (i as f32 / sample_rate as f32)).sin() * 12000.0) as i16;
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[test]
fn engine_synthetic_fallback_clock_advances_pauses_seeks_and_unloads_bgm() {
    let mut engine = AudioEngine::new();
    let info = engine.start().unwrap();
    assert!(info.running);
    assert!(info.sample_rate >= 44_100);

    // Load default synth key sounds and trigger them safely.
    engine.load_default_synth_key_sounds();
    engine.trigger_key_sound(KeySoundId::Tap, 1.0);
    engine.set_slide_hold_loop(true);
    engine.set_slide_hold_loop(false);

    // Decode BGM from local file path (no Base64).
    let tmp = std::env::temp_dir().join("aao_audio_engine_test_bgm.wav");
    std::fs::write(&tmp, make_wav(44_100, 44_100)).unwrap();
    let duration = engine.load_bgm_file(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert!((duration - 1.0).abs() < 0.01);

    engine.set_user_offset_ms(50.0);
    engine.seek(2.0, Some(2.5));
    engine.set_rate(1.25, PlaybackRateMode::Varispeed);
    engine.play();
    thread::sleep(Duration::from_millis(40));

    let t1 = engine.song_time_now();
    assert!(
        t1 > 1.95,
        "expected synthetic/audio clock to advance from ~1.95s, got {t1}"
    );

    engine.pause();
    let paused_t = engine.song_time_now();
    thread::sleep(Duration::from_millis(30));
    let paused_t2 = engine.song_time_now();
    assert!(
        (paused_t2 - paused_t).abs() < 0.005,
        "clock must stay frozen while paused"
    );

    engine.unload_bgm();
    engine.stop();
    assert!(!engine.stream_info().running);
}
