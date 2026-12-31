use std::env;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    for (key, relative) in [
        ("HEADER", "include/cxx.h"),
        ("HEADER_CODEC", "include/cxx_codec.h"),
        ("HEADER_FUNCTION", "include/cxx_function.h"),
        ("RUNTIME_SOURCE", "src/cxx.cc"),
    ] {
        let path = root.join(relative);
        assert!(path.is_file(), "missing CXX input: {}", path.display());
        println!("cargo:rerun-if-changed={relative}");
        println!("cargo:{key}={}", path.display());
    }

    // Only the ordinary entry sets built_with_cargo to pull in link-cplusplus.
    println!("cargo:rustc-check-cfg=cfg(built_with_cargo)");
    println!("cargo:rustc-check-cfg=cfg(compile_error_if_alloc)");
    println!("cargo:rustc-check-cfg=cfg(compile_error_if_std)");
    println!("cargo:rustc-check-cfg=cfg(cxx_experimental_no_alloc)");
    println!("cargo:rustc-check-cfg=cfg(skip_ui_tests)");
}
