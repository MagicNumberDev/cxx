#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        fn get(self: &NodeHandle) -> u32;
    }
}

fn main() {}
