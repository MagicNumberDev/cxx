fn main() {
    if cfg!(feature = "expected23") {
        let mut build = cxx_build::bridge("expected/generated.rs");
        build.include("expected");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            build.std("c++latest").flag_if_supported("/EHsc");
        } else {
            build.std("c++23");
        }
        build.compile("expected23");
        println!("cargo:rerun-if-changed=expected");
    }
    if cfg!(feature = "optional-ref26") {
        let mut build = cxx_build::bridge("optional-ref/generated.rs");
        build.include("optional-ref");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            // MSVC has no /std:c++26; it ignores -std:c++26 and falls back to
            // C++14, which fails the __cpp_lib_optional >= 202506L gate.
            build.std("c++latest").flag_if_supported("/EHsc");
        } else {
            build.std("c++26");
        }
        build.compile("optional-ref26");
        println!("cargo:rerun-if-changed=optional-ref");
    }
    let mut build = cxx_build::bridges([
        "src/sequences.rs",
        "src/outcome.rs",
        "src/arc.rs",
        "src/arc_threads.rs",
        "src/events.rs",
        "src/native_events.rs",
        "src/manual.rs",
        "src/mixed.rs",
        "src/templates.rs",
        "src/optional.rs",
        "src/reuse.rs",
        "src/composition.rs",
        "src/collections.rs",
        "src/container_codec.rs",
        "src/open_codec.rs",
        "src/mutation.rs",
        "src/window.rs",
        "src/text.rs",
        "src/values.rs",
        "src/references.rs",
    ]);
    build
        .include("include")
        .include("owner/include")
        .file("src/demo.cc")
        .file("src/native_events.cc")
        .file("src/open_codec.cc")
        .file("src/mutation.cc")
        .std(if cfg!(feature = "unicode20") {
            "c++20"
        } else {
            "c++17"
        });
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        build.flag_if_supported("/EHsc");
    }
    build.compile("cxx-extension-consumer");

    println!("cargo:rerun-if-changed=include/demo/types.hpp");
    println!("cargo:rerun-if-changed=include/demo/events.hpp");
    println!("cargo:rerun-if-changed=include/demo/native_events.hpp");
    println!("cargo:rerun-if-changed=owner/include");
    println!("cargo:rerun-if-changed=include/demo/composition.hpp");
    println!("cargo:rerun-if-changed=include/demo/mutation.hpp");
    println!("cargo:rerun-if-changed=include/demo/window.hpp");
    println!("cargo:rerun-if-changed=include/demo/text.hpp");
    println!("cargo:rerun-if-changed=include/demo/values.hpp");
    println!("cargo:rerun-if-changed=include/demo/references.hpp");
    println!("cargo:rerun-if-changed=include/demo/collections.hpp");
    println!("cargo:rerun-if-changed=include/demo/container_codec.hpp");
    println!("cargo:rerun-if-changed=include/demo/open_codec.hpp");
    println!("cargo:rerun-if-changed=include/demo/sequences.hpp");
    println!("cargo:rerun-if-changed=include/demo/outcome.hpp");
    println!("cargo:rerun-if-changed=include/demo/arc.hpp");
    println!("cargo:rerun-if-changed=include/demo/arc_threads.hpp");
    println!("cargo:rerun-if-changed=include/demo/mixed.hpp");
    println!("cargo:rerun-if-changed=src");
}
