use core::ffi::CStr;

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
