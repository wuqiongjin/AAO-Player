//! Control-plane C ABI exports for `aao-audio` (consumed by iOS Swift and Android JNI).

use core::ffi::c_char;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use aao_audio::{AudioEngine, IosSessionMetrics, KeySoundId};

static AUDIO_ENGINE: OnceLock<Mutex<AudioEngine>> = OnceLock::new();

fn with_engine<R>(f: impl FnOnce(&mut AudioEngine) -> R) -> Option<R> {
    let lock = AUDIO_ENGINE.get_or_init(|| Mutex::new(AudioEngine::new()));
    lock.lock().ok().map(|mut guard| f(&mut guard))
}

/// Serializes the current audio stream diagnostics and `ClockAnchor` as a compact JSON string.
pub fn audio_status_json() -> String {
    let (info, anchor) =
        with_engine(|engine| (engine.stream_info(), engine.clock_anchor())).unwrap_or_default();

    let safe_f64 = |v: f64| if v.is_finite() { v } else { 0.0 };
    format!(
        concat!(
            "{{",
            "\"backendName\":\"{}\",",
            "\"sharingMode\":\"{}\",",
            "\"performanceMode\":\"{}\",",
            "\"sampleRate\":{},",
            "\"framesPerBurst\":{},",
            "\"estimatedLatencyMs\":{:.2},",
            "\"running\":{},",
            "\"hardwareBacked\":{},",
            "\"reconnectCount\":{},",
            "\"songTimeSec\":{:.6},",
            "\"rawAudioTimeSec\":{:.6},",
            "\"hostTimeNs\":{},",
            "\"playbackRate\":{:.4},",
            "\"userOffsetMs\":{:.2},",
            "\"isPlaying\":{}",
            "}}"
        ),
        escape_json_str(&info.backend_name),
        escape_json_str(&info.sharing_mode),
        escape_json_str(&info.performance_mode),
        info.sample_rate,
        info.frames_per_burst,
        safe_f64(info.estimated_latency_ms),
        info.running,
        info.hardware_backed,
        info.reconnect_count,
        safe_f64(anchor.song_time_sec),
        safe_f64(anchor.raw_audio_time_sec),
        anchor.host_time_ns,
        safe_f64(anchor.playback_rate),
        safe_f64(anchor.user_offset_sec * 1_000.0),
        anchor.is_playing,
    )
}

fn escape_json_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_start() -> i32 {
    let ok = with_engine(|engine| {
        if engine.start().is_ok() {
            engine.load_default_synth_key_sounds();
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if ok { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_stop() -> i32 {
    let _ = with_engine(|engine| engine.stop());
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_trigger_key_sound(id: u8, gain: f32) -> i32 {
    let Some(slot) = KeySoundId::from_u8(id) else {
        return -1;
    };
    let ok = with_engine(|engine| {
        engine.trigger_key_sound(slot, gain);
        true
    })
    .unwrap_or(false);
    if ok { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_slide_hold_loop(active: bool) -> i32 {
    let _ = with_engine(|engine| engine.set_slide_hold_loop(active));
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_metronome(enabled: bool, bpm: f64, beats_per_bar: u8) -> i32 {
    let _ = with_engine(|engine| engine.set_metronome(enabled, bpm, beats_per_bar));
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_key_sound_enabled(enabled: bool) -> i32 {
    let _ = with_engine(|engine| engine.set_key_sound_enabled(enabled));
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_user_offset_ms(offset_ms: f64) -> i32 {
    let _ = with_engine(|engine| engine.set_user_offset_ms(offset_ms));
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_status_json() -> *mut c_char {
    let json = audio_status_json();
    match CString::new(json) {
        Ok(cstr) => cstr.into_raw(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// # Safety
/// `ptr` must either be null or a pointer previously returned by [`aao_audio_status_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(unsafe { CString::from_raw(ptr) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_ios_session_updated(
    sample_rate: u32,
    io_buffer_sec: f64,
    output_latency_sec: f64,
) {
    let metrics = IosSessionMetrics {
        sample_rate,
        io_buffer_sec,
        output_latency_sec,
    };
    let _ = with_engine(|engine| engine.on_ios_session_updated(metrics));
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_ios_interruption(began: bool, should_resume: bool) {
    let _ = with_engine(|engine| engine.on_ios_interruption(began, should_resume));
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_ios_route_change(
    sample_rate: u32,
    io_buffer_sec: f64,
    output_latency_sec: f64,
) {
    let metrics = IosSessionMetrics {
        sample_rate,
        io_buffer_sec,
        output_latency_sec,
    };
    let _ = with_engine(|engine| engine.on_ios_route_change(metrics));
}
