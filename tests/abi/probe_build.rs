use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::var_os("ABI_CPP_DIR").expect("ABI_CPP_DIR"));
    cc::Build::new()
        .cpp(true)
        .std("c++14")
        .include(&dir)
        .file(dir.join("bridge.cc"))
        .file(dir.join("native.cc"))
        .compile("abi_bridge");
    println!("cargo:rerun-if-env-changed=ABI_CPP_DIR");
    println!("cargo:rerun-if-changed={}", dir.join("bridge.cc").display());
    println!("cargo:rerun-if-changed={}", dir.join("native.cc").display());
}
