#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        #[cxx_arg(name = "node", native = NodeHandle, via = "demo::NodeCodec")]
        fn borrowed(node: &'static Node) -> Result<()>;
        #[cxx_arg(name = "text", native = NodeHandle, via = "demo::NodeCodec")]
        fn text(text: &'static str) -> Result<()>;
        #[cxx_arg(name = "slice", native = NodeHandle, via = "demo::NodeCodec")]
        fn slice(slice: &'static [u8]) -> Result<()>;
        #[cxx_arg(name = "raw", native = NodeHandle, via = "demo::NodeCodec")]
        unsafe fn raw(raw: *const Node) -> Result<()>;
    }
}

fn main() {}
