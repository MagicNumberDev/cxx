fn main() {
    cxx_build::bridges(["src/manual.rs", "src/templates.rs"])
        .include("include")
        .file("src/demo.cc")
        .compile("cxx-extension-consumer");

    println!("cargo:rerun-if-changed=include/demo/types.hpp");
    println!("cargo:rerun-if-changed=src/demo.cc");
}
