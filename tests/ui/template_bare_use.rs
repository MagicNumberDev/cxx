#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        fn inspect(handle: &Handle);
        fn make() -> UniquePtr<NodeHandle>;
    }
}

fn main() {}
