#[cxx::bridge(namespace = "demo")]
mod ffi {
    extern "Rust" {
        #[cxx_return(native = Node, via = "demo::NodeCodec")]
        fn make() -> Result<SharedPtr<Node>>;
    }

    unsafe extern "C++" {
        type Node;
    }
}

fn main() {}
