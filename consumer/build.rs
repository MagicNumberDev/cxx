fn main() {
    if cfg!(feature = "optional-ref26") {
        cxx_build::bridge("optional-ref/generated.rs")
            .include("optional-ref")
            .std("c++26")
            .compile("optional-ref26");
        println!("cargo:rerun-if-changed=optional-ref");
    }
    let mut build = cxx_build::bridges([
        "src/events.rs",
        "src/native_events.rs",
        "src/manual.rs",
        "src/templates.rs",
        "src/optional.rs",
        "src/reuse.rs",
        "src/composition.rs",
        "src/collections.rs",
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
    println!("cargo:rerun-if-changed=src");
}
