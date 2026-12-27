#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        #[cxx_return(native = Handle, via = "demo::NodeCodec")]
        fn make() -> Result<SharedPtr<Node>>;
    }
}

fn main() {}
