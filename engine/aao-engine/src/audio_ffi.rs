//! Control-plane C ABI exports for `aao-audio` (consumed by iOS Swift and Android JNI).

use core::ffi::c_char;
use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use aao_audio::{AudioEngine, ClockAnchor, ClockAnchorSlot, IosSessionMetrics, KeySoundId, PlaybackRateMode, decode_audio_file, decode_slide_hold_loop_file};

static AUDIO_ENGINE: OnceLock<Mutex<AudioEngine>> = OnceLock::new();

fn with_engine<R>(f: impl FnOnce(&mut AudioEngine) -> R) -> Option<R> {
    let lock = AUDIO_ENGINE.get_or_init(|| Mutex::new(AudioEngine::new()));
    lock.lock().ok().map(|mut guard| f(&mut guard))
}

/// Returns the shared lock-free clock anchor slot owned by the global `AudioEngine`.
pub fn audio_clock_anchor_slot() -> Arc<ClockAnchorSlot> {
    with_engine(|engine| engine.anchor_slot()).unwrap_or_else(|| Arc::new(ClockAnchorSlot::new()))
}

/// Reads the current audio clock anchor (lock-free when hardware-backed, short lock otherwise).
pub fn audio_clock_snapshot() -> ClockAnchor {
    with_engine(|engine| engine.clock_anchor()).unwrap_or_default()
}

/// Fast non-blocking trigger path used by the 120Hz gameplay thread.
pub fn audio_trigger_key_sound_spec(spec: aao_chart::KeySoundSpec, gain: f32) {
    let slot = match spec.kind {
        aao_chart::KeySoundKind::Tap => KeySoundId::Tap,
        aao_chart::KeySoundKind::Flick => KeySoundId::Flick,
        aao_chart::KeySoundKind::Skill => KeySoundId::Skill,
        aao_chart::KeySoundKind::Slide => KeySoundId::Slide,
        aao_chart::KeySoundKind::Directional => match spec.tier {
            2 => KeySoundId::Directional2,
            3 => KeySoundId::Directional3,
            _ => KeySoundId::Directional1,
        },
    };
    let _ = with_engine(|engine| engine.trigger_key_sound(slot, gain));
}

/// Updates the dedicated slide-hold loop channel from the gameplay thread.
/// Fast non-blocking trigger path by direct `KeySoundId` (used by `aao-judge` tiered key sounds).
pub fn audio_trigger_key_sound_id(id: KeySoundId, gain: f32) {
    let _ = with_engine(|engine| engine.trigger_key_sound(id, gain));
}

pub fn audio_set_slide_hold_loop_active(active: bool) {
    let _ = with_engine(|engine| engine.set_slide_hold_loop(active));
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
    // Real key-sound samples are loaded explicitly from the active pack (ticket 03 scope 5).
    // Synthetic tones are only used by the host/stub backend and unit tests.
    let ok = with_engine(|engine| engine.start().is_ok()).unwrap_or(false);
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

/// Converts an optional NUL-terminated UTF-8 path into a [`PathBuf`].
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated string.
unsafe fn c_path(path: *const c_char) -> Result<Option<PathBuf>, ()> {
    if path.is_null() {
        return Ok(None);
    }
    let text = unsafe { CStr::from_ptr(path) }.to_str().map_err(|_| ())?;
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(text)))
    }
}

/// Loads one real key-sound sample from a local filesystem path, resampled to the active
/// hardware output rate. `path == NULL` or `""` clears the slot (silent).
///
/// Returns `0` on success, `-1` on decode/engine failure, `-2` for an invalid slot id,
/// and `-3` for an invalid (non-UTF-8) path.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_audio_load_key_sound(id: u8, path: *const c_char) -> i32 {
    let Some(slot) = KeySoundId::from_u8(id) else {
        return -2;
    };
    let Ok(path) = (unsafe { c_path(path) }) else {
        return -3;
    };
    match path {
        None => {
            let _ = with_engine(|engine| engine.clear_key_sound(slot));
            0
        }
        Some(path) => {
            // Decode and resample outside Mutex<AudioEngine> so 120Hz gameplay key-sound triggers never block.
            let target_sr = with_engine(|engine| engine.output_sample_rate()).unwrap_or(48_000);
            let Ok(buffer) = load_key_sound_buffer(&path, target_sr) else {
                return -1;
            };
            with_engine(|engine| engine.swap_key_sound_buffer(slot, Some(buffer)))
                .map(|_| 0)
                .unwrap_or(-1)
        }
    }
}

#[inline]
fn load_key_sound_buffer(
    path: &std::path::Path,
    target_sr: u32,
) -> Result<std::sync::Arc<aao_audio::AudioBuffer>, aao_audio::AudioError> {
    decode_audio_file(path, target_sr)
}

#[inline]
fn load_slide_hold_buffer(
    path: &std::path::Path,
    target_sr: u32,
) -> Result<std::sync::Arc<aao_audio::AudioBuffer>, aao_audio::AudioError> {
    decode_slide_hold_loop_file(path, target_sr)
}

/// Loads the optional slide-hold loop sample. `path == NULL` or `""` keeps the channel silent.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_audio_load_slide_hold_loop(path: *const c_char) -> i32 {
    let Ok(path) = (unsafe { c_path(path) }) else {
        return -1;
    };
    match path {
        None => {
            let _ = with_engine(|engine| engine.clear_slide_hold_loop());
            0
        }
        Some(path) => {
            let target_sr = with_engine(|engine| engine.output_sample_rate()).unwrap_or(48_000);
            let Ok(buffer) = load_slide_hold_buffer(&path, target_sr) else {
                return -1;
            };
            with_engine(|engine| engine.swap_slide_hold_loop_buffer(Some(buffer)))
                .map(|_| 0)
                .unwrap_or(-1)
        }
    }
}

/// Loads a real BGM file from a local path (MP3/OGG/WAV, resampled to hardware rate) and
/// returns its duration in seconds, or a negative value on failure.
///
/// # Safety
/// `path` must be a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_audio_load_bgm(path: *const c_char) -> f64 {
    let Ok(Some(path)) = (unsafe { c_path(path) }) else {
        return -1.0;
    };
    let target_sr = with_engine(|engine| engine.output_sample_rate()).unwrap_or(48_000);
    let Ok(buffer) = decode_audio_file(&path, target_sr) else {
        return -1.0;
    };
    with_engine(|engine| engine.swap_bgm_buffer(Some(buffer))).unwrap_or(-1.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_play() -> i32 {
    with_engine(|engine| engine.play()).map(|_| 0).unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_pause() -> i32 {
    with_engine(|engine| engine.pause())
        .map(|_| 0)
        .unwrap_or(-1)
}

/// Seeks the master clock/BGM. `bgm_gate_sec > 0` keeps BGM silent until that song time
/// (practice-mode leading silence); otherwise BGM starts immediately at `song_time_sec`.
#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_seek(song_time_sec: f64, bgm_gate_sec: f64) -> i32 {
    let gate = if bgm_gate_sec.is_finite() && bgm_gate_sec > 0.0 {
        Some(bgm_gate_sec)
    } else {
        None
    };
    with_engine(|engine| engine.seek(song_time_sec, gate))
        .map(|_| 0)
        .unwrap_or(-1)
}

/// Sets practice-mode playback rate (Varispeed). Clamped to `0.25..=4.0` by the mixer.
#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_rate(rate: f64) -> i32 {
    with_engine(|engine| engine.set_rate(rate, PlaybackRateMode::Varispeed))
        .map(|_| 0)
        .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_bgm_volume(volume: f32) -> i32 {
    with_engine(|engine| engine.set_bgm_volume(volume))
        .map(|_| 0)
        .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_set_se_volume(volume: f32) -> i32 {
    with_engine(|engine| engine.set_se_volume(volume))
        .map(|_| 0)
        .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_audio_unload_bgm() -> i32 {
    with_engine(|engine| engine.unload_bgm())
        .map(|_| 0)
        .unwrap_or(-1)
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

#[cfg(test)]
mod ffi_loader_tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn load_key_sound_keeps_raw_oneshot_while_hold_trims_loop() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(".local-assets/packs/bundled/aao-packs/keysound/skin00");
        let hold_path = root.join("SE_RHYTHM_TAP_LONG.mp3");
        let tap_path = root.join("perfect.mp3");
        if !hold_path.exists() || !tap_path.exists() {
            return;
        }
        let target_sr = 48_000;
        let raw_tap = decode_audio_file(&tap_path, target_sr).unwrap();
        let raw_hold = decode_audio_file(&hold_path, target_sr).unwrap();
        let loaded_tap = load_key_sound_buffer(&tap_path, target_sr).unwrap();
        let loaded_hold = load_slide_hold_buffer(&hold_path, target_sr).unwrap();
        assert_eq!(loaded_tap.frame_count(), raw_tap.frame_count());
        assert!(loaded_hold.frame_count() < raw_hold.frame_count());

        let c_tap = CString::new(tap_path.to_string_lossy().as_bytes()).unwrap();
        let c_hold = CString::new(hold_path.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(unsafe { aao_audio_load_key_sound(0, c_tap.as_ptr()) }, 0);
        assert_eq!(unsafe { aao_audio_load_slide_hold_loop(c_hold.as_ptr()) }, 0);
        assert_eq!(unsafe { aao_audio_load_slide_hold_loop(core::ptr::null()) }, 0);
    }
}
