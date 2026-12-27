fn main() {
    let mut build = cxx_build::bridge("src/lib.rs");
    build.include("include").std("c++17");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.flag_if_supported("/EHsc");
    }
    build.compile("composition-owner");
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=src");
}
