#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        fn share(handle: SharedPtr<&NodeHandle>);
        fn watch(handle: WeakPtr<&NodeHandle>);
        fn list(handles: &CxxVector<&NodeHandle>);
    }
}

fn main() {}
