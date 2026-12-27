#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        fn take(handle: NodeHandle);
        fn take_vec(v: CxxVector<NodeHandle>);
        fn unpinned(v: &mut CxxVector<NodeHandle>);
    }
}

fn main() {}
