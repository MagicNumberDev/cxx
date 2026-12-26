//! The same C++ functions through named instances of templates. The header
//! needs no `using` for this: `NodeHandle` is a local name for the instance
//! written in `#[cxx_instance(...)]`.

#[cxx::bridge(namespace = "demo")]
pub mod ffi {
    unsafe extern "C++" {
        include!("demo/types.hpp");

        type Node;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        // The handwritten bridge declares `handle_id` and friends already. A
        // bridge defines an entry point for every function it declares, named
        // after the function's Rust name, so one name cannot be declared by
        // two bridges in a crate.
        fn instance_handle_id(handle: &NodeHandle) -> usize;
        fn instance_handle_reset(handle: Pin<&mut NodeHandle>, id: usize);
        fn make_instance_handle(id: usize) -> UniquePtr<NodeHandle>;
        fn release_instance_handle(handle: UniquePtr<NodeHandle>) -> usize;
    }
}
