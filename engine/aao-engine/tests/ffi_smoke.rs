use core::ffi::CStr;
use std::ffi::CString;
use std::path::{Path, PathBuf};

fn real_keysound() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("AAO_TEST_KEYSOUND_DIR") {
        let path = PathBuf::from(path);
        return path.is_dir().then_some(path.join("perfect.mp3"));
    }
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)?
        .to_path_buf();
    let path = repo_root.join(".local-assets/packs/bundled/aao-packs/keysound/skin00/perfect.mp3");
    path.is_file().then_some(path)
}

#[test]
fn c_abi_returns_expected_version_string() {
    let ptr = aao_engine::aao_engine_version();
    assert!(!ptr.is_null(), "aao_engine_version() must not return null");

    // SAFETY: aao_engine_version() returns a valid static NUL-terminated UTF-8 C string.
    let version = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("aao_engine_version() must be valid UTF-8");

    assert_eq!(version, "aao-engine 0.1.0");
}

#[test]
fn rust_api_exposes_version_and_all_subsystems() {
    assert_eq!(aao_engine::engine_version(), "aao-engine 0.1.0");
    assert_eq!(
        aao_engine::active_crates(),
        ["aao-chart", "aao-judge", "aao-audio", "aao-render"]
    );
}

#[test]
fn c_abi_loads_real_key_sound_from_path_and_clears_slot() {
    let Some(path) = real_keysound() else {
        eprintln!("[skip] real keysound asset not found under .local-assets/");
        return;
    };

    assert_eq!(aao_engine::audio_ffi::aao_audio_start(), 0);
    let c_path =
        CString::new(path.to_string_lossy().as_bytes()).expect("path must not contain NUL");
    // SAFETY: `c_path` is a valid NUL-terminated UTF-8 string for the duration of the call.
    assert_eq!(
        unsafe { aao_engine::audio_ffi::aao_audio_load_key_sound(0, c_path.as_ptr()) },
        0
    );
    // NULL clears the slot (silent).
    // SAFETY: null is explicitly accepted by aao_audio_load_key_sound.
    assert_eq!(
        unsafe { aao_engine::audio_ffi::aao_audio_load_key_sound(0, core::ptr::null()) },
        0
    );
    // Out-of-range slot ids are rejected.
    // SAFETY: `c_path` is still valid.
    assert_eq!(
        unsafe { aao_engine::audio_ffi::aao_audio_load_key_sound(99, c_path.as_ptr()) },
        -2
    );
    assert_eq!(aao_engine::audio_ffi::aao_audio_stop(), 0);
}

#[test]
fn c_abi_loads_slide_hold_loop_and_clears_slot() {
    let Some(tap_path) = real_keysound() else {
        eprintln!("[skip] real keysound asset not found under .local-assets/");
        return;
    };
    let hold_path = tap_path.with_file_name("SE_RHYTHM_TAP_LONG.mp3");
    if !hold_path.is_file() {
        return;
    }

    assert_eq!(aao_engine::audio_ffi::aao_audio_start(), 0);
    let c_path =
        CString::new(hold_path.to_string_lossy().as_bytes()).expect("path must not contain NUL");
    // SAFETY: `c_path` is a valid NUL-terminated UTF-8 string.
    assert_eq!(
        unsafe { aao_engine::audio_ffi::aao_audio_load_slide_hold_loop(c_path.as_ptr()) },
        0
    );
    // SAFETY: null clears the hold loop slot.
    assert_eq!(
        unsafe { aao_engine::audio_ffi::aao_audio_load_slide_hold_loop(core::ptr::null()) },
        0
    );
    assert_eq!(aao_engine::audio_ffi::aao_audio_stop(), 0);
}
