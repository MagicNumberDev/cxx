//! The handwritten path: what a bridge has to look like without the
//! extensions in this fork. It is kept as the behavioral reference for them.

pub struct Transform(Box<dyn Fn(i32) -> i32 + Send + Sync>);

impl Transform {
    pub fn new(f: impl Fn(i32) -> i32 + Send + Sync + 'static) -> Self {
        Transform(Box::new(f))
    }
}

#[cxx::bridge(namespace = "demo")]
pub mod ffi {
    extern "Rust" {
        type Transform;

        fn call(transform: &Transform, n: i32) -> i32;
    }

    unsafe extern "C++" {
        include!("demo/types.hpp");

        // The header provides `using NodeHandle = Handle<Node>;` for this.
        type Node;
        type NodeHandle;

        fn handle_id(handle: &NodeHandle) -> usize;
        fn handle_reset(handle: Pin<&mut NodeHandle>, id: usize);
        fn make_handle(id: usize) -> UniquePtr<NodeHandle>;
        fn release_handle(handle: UniquePtr<NodeHandle>) -> usize;

        fn install(transform: Box<Transform>) -> Result<()>;
        fn invoke_saved(n: i32) -> Result<i32>;
        fn clear();
    }
}

fn call(transform: &Transform, n: i32) -> i32 {
    (transform.0)(n)
}
