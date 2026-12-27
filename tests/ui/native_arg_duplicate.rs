#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        #[cxx_arg(name = "node", native = NodeHandle, via = "demo::NodeCodec")]
        #[cxx_arg(name = "node", native = NodeHandle, via = "demo::NodeCodec")]
        fn save(node: SharedPtr<Node>) -> Result<()>;
    }
}

fn main() {}
