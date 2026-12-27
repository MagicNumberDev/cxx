fn main() {
    let mut build = cxx_build::bridges(["src/manual.rs", "src/templates.rs"]);
    build.include("include").file("src/demo.cc").std("c++17");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.flag_if_supported("/EHsc");
    }
    build.compile("cxx-extension-consumer");

    println!("cargo:rerun-if-changed=include/demo/types.hpp");
    println!("cargo:rerun-if-changed=src/demo.cc");
}
