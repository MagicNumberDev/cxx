#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        fn as_shared(handle: SharedPtr<NodeHandle>);
        fn as_weak(handle: WeakPtr<NodeHandle>);
    }
}

fn main() {}
