//! Unified FFI entry point for AAO Player's cross-platform Rust gameplay engine.
//!
//! - Android (Kotlin): JNI exports in [`android`] compiled into `libaao_engine.so` via `cargo-ndk`.
//! - iOS (Swift): C ABI exports (`aao_engine.h`) packaged into `AaoEngine.xcframework`.

use core::ffi::{CStr, c_char};

#[cfg(target_os = "android")]
mod android;
pub mod audio_ffi;
pub mod render_ffi;

const ENGINE_VERSION_CSTR: &CStr = match CStr::from_bytes_with_nul(
    concat!("aao-engine ", env!("CARGO_PKG_VERSION"), "\0").as_bytes(),
) {
    Ok(cstr) => cstr,
    Err(_) => panic!("ENGINE_VERSION_CSTR must be a valid NUL-terminated string"),
};

/// Returns the Rust engine version string (e.g. `"aao-engine 0.1.0"`).
pub fn engine_version() -> &'static str {
    ENGINE_VERSION_CSTR
        .to_str()
        .expect("ENGINE_VERSION_CSTR is valid UTF-8")
}

/// Returns the four core workspace subsystem crate names linked into `aao-engine`.
pub fn active_crates() -> [&'static str; 4] {
    [
        aao_chart::CRATE_NAME,
        aao_judge::CRATE_NAME,
        aao_audio::CRATE_NAME,
        aao_render::CRATE_NAME,
    ]
}

/// C ABI smoke export returning a static NUL-terminated UTF-8 version string.
///
/// The returned pointer is statically allocated and must NOT be freed by callers.
#[unsafe(no_mangle)]
pub extern "C" fn aao_engine_version() -> *const c_char {
    ENGINE_VERSION_CSTR.as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_ffi_smoke_roundtrip_produces_valid_status_json() {
        assert_eq!(audio_ffi::aao_audio_start(), 0);
        assert_eq!(audio_ffi::aao_audio_trigger_key_sound(0, 1.0), 0);
        assert_eq!(audio_ffi::aao_audio_trigger_key_sound(99, 1.0), -1);
        assert_eq!(audio_ffi::aao_audio_set_metronome(true, 120.0, 4), 0);
        assert_eq!(audio_ffi::aao_audio_set_user_offset_ms(35.0), 0);

        let ptr = audio_ffi::aao_audio_status_json();
        assert!(!ptr.is_null());
        // SAFETY: `ptr` was just returned by `aao_audio_status_json`.
        let json = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned();
        unsafe { audio_ffi::aao_string_free(ptr) };

        assert!(json.contains("\"running\":true"));
        assert!(json.contains("\"userOffsetMs\":35.00"));
        assert_eq!(audio_ffi::aao_audio_stop(), 0);
    }

    #[test]
    fn render_session_handles_twenty_start_stop_cycles_and_touch_push() {
        for _ in 0..20 {
            assert_eq!(render_ffi::aao_render_session_start(None, core::ptr::null_mut()), 0);
            assert!(render_ffi::aao_render_push_touch(0, 0, 500.0, 900.0, 1_000_000, false));
            assert!(render_ffi::aao_render_push_touch(0, 2, 500.0, 900.0, 2_000_000, false));
            render_ffi::aao_render_notify_vsync();
            assert_eq!(render_ffi::aao_render_set_safe_insets(64.0, 0.0, 32.0, 20.0), 0);
            assert_eq!(render_ffi::aao_render_session_stop(), 0);
        }
    }
}
