//! The same C++ functions through named instances of templates. The header
//! needs no `using` for this: `NodeHandle` is a local name for the instance
//! written in `#[cxx_instance(...)]`.

pub struct Closure(Box<dyn Fn(i32) -> i32 + Send + Sync>);

impl Closure {
    pub fn new(f: impl Fn(i32) -> i32 + Send + Sync + 'static) -> Self {
        Closure(Box::new(f))
    }
}

fn call_closure(closure: &Closure, n: i32) -> i32 {
    (closure.0)(n)
}

#[cxx::bridge(namespace = "demo")]
pub mod ffi {
    struct OptInt {
        present: bool,
        value: i32,
    }

    extern "Rust" {
        type Closure;

        fn call_closure(closure: &Closure, n: i32) -> i32;
    }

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

        fn id(self: &Node) -> usize;

        // The C++ function returns a `Handle<Node>` by value; Rust receives
        // the `SharedPtr<Node>` that the codec lowers it into.
        #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
        fn make_native_handle(id: usize) -> Result<SharedPtr<Node>>;

        // The C++ function takes a `Handle<Node>` by value; Rust passes the
        // `SharedPtr<Node>` that the codec lifts into it.
        #[cxx_arg(name = "handle", native = NodeHandle, via = "demo::NodeArgCodec")]
        fn save_native_handle(handle: SharedPtr<Node>) -> Result<()>;
        fn saved_native_id() -> usize;

        // The C++ function takes std::function<int32_t(int32_t)>; the codec
        // lifts Box<Closure> into it.
        #[cxx_arg(name = "closure", via = "demo::ClosureFn")]
        fn install_closure(closure: Box<Closure>) -> Result<()>;
        fn invoke_closure(n: i32) -> Result<i32>;
        fn clear_closure();

        // A C++-created owning function, called explicitly from Rust.
        type CxxFunction;
        fn make_cxx_function(offset: i32) -> UniquePtr<CxxFunction>;
        fn call_cxx_function(function: &CxxFunction, n: i32) -> i32;

        // std::optional via codecs; the shared struct is defined in the header
        // and checked against this layout by the generated code.
        type MoveOnly;
        fn value(self: &MoveOnly) -> i32;
        fn make_move_only(value: i32) -> UniquePtr<MoveOnly>;

        #[cxx_return(via = "demo::OptIntCodec")]
        #[cxx_arg(name = "value", via = "demo::OptIntCodec")]
        fn roundtrip_opt_int(value: OptInt) -> Result<OptInt>;

        #[cxx_return(via = "demo::MoveOnlyCodec")]
        #[cxx_arg(name = "value", via = "demo::MoveOnlyCodec")]
        fn roundtrip_opt_move(value: UniquePtr<MoveOnly>) -> Result<UniquePtr<MoveOnly>>;

        #[cxx_return(via = "demo::FailingMoveCodec")]
        #[cxx_arg(name = "value", via = "demo::FailingMoveCodec")]
        fn failing_opt_move(value: UniquePtr<MoveOnly>) -> Result<UniquePtr<MoveOnly>>;
    }
}
