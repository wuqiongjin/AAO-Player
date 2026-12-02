//! Unified FFI entry point for AAO Player's cross-platform Rust gameplay engine.
//!
//! - Android (Kotlin): JNI exports in [`android`] compiled into `libaao_engine.so` via `cargo-ndk`.
//! - iOS (Swift): C ABI exports (`aao_engine.h`) packaged into `AaoEngine.xcframework`.

use core::ffi::{CStr, c_char};

#[cfg(target_os = "android")]
mod android;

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
