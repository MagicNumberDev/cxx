// Keep this input usable with the upstream cxxbridge CLI.
#[cxx::bridge(namespace = "abi")]
mod ffi {
    struct Point {
        x: i32,
        y: i32,
    }

    unsafe extern "C++" {
        include!("types.h");
        type Node;
        fn nodes() -> UniquePtr<CxxVector<Node>>;
        fn first(items: &CxxVector<Node>) -> &Node;
        fn shared(node: &Node) -> SharedPtr<Node>;
        fn own() -> UniquePtr<Node>;
    }

    extern "Rust" {
        fn visit(node: &Node, point: &Point) -> u32;
    }
}
