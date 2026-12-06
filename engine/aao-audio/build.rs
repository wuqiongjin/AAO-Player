fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // `oboe-sys` compiles Oboe C++ sources without emitting stdcxx link directives in its
        // build script. Pass `-lc++_static -lc++abi` to the NDK clang linker (there are no `.so`
        // counterparts for these, so clang resolves NDK's `libc++_static.a` and `libc++abi.a`
        // statically with zero `libc++_shared.so` runtime dependency).
        println!("cargo:rustc-link-lib=c++_static");
        println!("cargo:rustc-link-lib=c++abi");
    }
}
