#[cxx::bridge(namespace = "demo")]
mod ffi {
    extern "Rust" {
        #[cxx_arg(name = "node", native = Node, via = "demo::NodeCodec")]
        fn save(node: SharedPtr<Node>) -> Result<()>;
    }

    unsafe extern "C++" {
        type Node;
    }
}

fn main() {}
