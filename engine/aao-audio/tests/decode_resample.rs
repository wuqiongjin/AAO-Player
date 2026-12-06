use aao_audio::{
    AudioBuffer, KeySoundId, decode_audio_bytes, decode_audio_file, resample_stereo_interleaved,
    synthesize_default_key_sound, synthesize_metronome_tick, synthesize_slide_hold_loop,
};
use std::f32::consts::TAU;

fn build_pcm16_wav(sample_rate: u32, channels: u16, frames: &[i16]) -> Vec<u8> {
    let data_bytes = (frames.len() * 2) as u32;
    let byte_rate = sample_rate * u32::from(channels) * 2;
    let block_align = channels * 2;
    let riff_size = 36 + data_bytes;

    let mut out = Vec::with_capacity((44 + data_bytes) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in frames {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[test]
fn resampler_44100_to_48000_preserves_duration_and_sine_wave_fidelity() {
    let src_rate = 44_100u32;
    let dst_rate = 48_000u32;
    let freq = 440.0f32;
    let duration_sec = 0.25f32;
    let src_frames = (src_rate as f32 * duration_sec).round() as usize;
    let mut src = Vec::with_capacity(src_frames * 2);
    for i in 0..src_frames {
        let t = i as f32 / src_rate as f32;
        let l = (TAU * freq * t).sin() * 0.7;
        let r = (TAU * (freq * 2.0) * t).sin() * 0.5;
        src.push(l);
        src.push(r);
    }

    let dst = resample_stereo_interleaved(&src, src_rate, dst_rate);
    let dst_frames = dst.len() / 2;
    let expected_frames =
        ((src_frames as f64) * (dst_rate as f64) / (src_rate as f64)).round() as usize;
    assert!((dst_frames as isize - expected_frames as isize).abs() <= 2);

    // Check interior samples (away from boundary filter edge) match analytical 440Hz/880Hz sine.
    let mut max_err_l = 0.0f32;
    let mut max_err_r = 0.0f32;
    for i in 32..(dst_frames - 32) {
        let t = i as f32 / dst_rate as f32;
        let exp_l = (TAU * freq * t).sin() * 0.7;
        let exp_r = (TAU * (freq * 2.0) * t).sin() * 0.5;
        max_err_l = max_err_l.max((dst[i * 2] - exp_l).abs());
        max_err_r = max_err_r.max((dst[i * 2 + 1] - exp_r).abs());
    }
    assert!(
        max_err_l < 0.01,
        "left channel resample error too high: {max_err_l}"
    );
    assert!(
        max_err_r < 0.02,
        "right channel resample error too high: {max_err_r}"
    );
}

#[test]
fn decode_mono_wav_from_bytes_and_file_resamples_to_hardware_rate() {
    let src_rate = 44_100u32;
    let src_frames = 4_410usize; // 0.1s
    let mut pcm = Vec::with_capacity(src_frames);
    for i in 0..src_frames {
        let s = ((TAU * 500.0 * (i as f32 / src_rate as f32)).sin() * 16000.0) as i16;
        pcm.push(s);
    }
    let wav = build_pcm16_wav(src_rate, 1, &pcm);

    let buf: AudioBuffer = (*decode_audio_bytes(wav.clone(), Some("wav"), 48_000).unwrap()).clone();
    assert_eq!(buf.sample_rate(), 48_000);
    assert!((buf.duration_sec() - 0.1).abs() < 0.002);
    // Mono input must be duplicated equally to L and R channels.
    for frame in 0..buf.frame_count() {
        let (l, r) = buf.frame(frame);
        assert!((l - r).abs() < 1e-6);
    }

    // Verify local file-path decoding works directly without Base64 bridge.
    let tmp_path = std::env::temp_dir().join("aao_audio_test_decode_mono.wav");
    std::fs::write(&tmp_path, &wav).unwrap();
    let file_buf = decode_audio_file(&tmp_path, 48_000).unwrap();
    let _ = std::fs::remove_file(&tmp_path);
    assert_eq!(file_buf.sample_rate(), 48_000);
    assert_eq!(file_buf.frame_count(), buf.frame_count());
}

#[test]
fn decode_invalid_bytes_returns_error() {
    let err = decode_audio_bytes(b"not valid audio".to_vec(), Some("mp3"), 48_000);
    assert!(err.is_err());
}

#[test]
fn synthesized_builtin_tones_are_bounded_non_empty_and_stereo() {
    let tick = synthesize_metronome_tick(48_000, false);
    let accent = synthesize_metronome_tick(48_000, true);
    assert!(tick.frame_count() > 200);
    assert!(accent.frame_count() > 200);
    assert!(
        tick.samples()
            .iter()
            .all(|s| s.is_finite() && s.abs() <= 1.0)
    );

    for id in KeySoundId::ALL {
        let ks = synthesize_default_key_sound(48_000, id);
        assert!(ks.frame_count() > 200);
        let peak = ks.samples().iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(
            peak > 0.1 && peak <= 1.0,
            "unexpected peak {peak} for {id:?}"
        );
    }

    let hold = synthesize_slide_hold_loop(48_000);
    assert!(hold.frame_count() > 1000);
    assert!(
        hold.samples()
            .iter()
            .all(|s| s.is_finite() && s.abs() <= 1.0)
    );
}
