#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;
    }
}

fn main() {}
