#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
        fn borrowed() -> Result<&'static Node>;
        #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
        fn text() -> Result<&'static str>;
        #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
        fn slice() -> Result<&'static [u8]>;
        #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
        unsafe fn raw() -> Result<*const Node>;
    }
}

fn main() {}
