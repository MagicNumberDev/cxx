#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_arg(name = "node", via = "demo::NodeCodec")]
        fn take(node: &'static Node) -> Result<()>;
    }
}

fn main() {}
