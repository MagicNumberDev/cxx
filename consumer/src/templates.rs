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

// The outer template call holds both views while the old bridge succeeds
// and the template bridge fails in lower. Each must restore the outer pair.
fn reenter_scoped_pair() -> bool {
    use ffi::{legacy_scoped_pair, make_owner, scoped_pair};
    legacy_scoped_pair(make_owner(10), make_owner(20), make_owner(30))
        .is_ok_and(|p| p.as_ref().is_some_and(|owner| owner.id() == 20))
        && scoped_pair(make_owner(10), make_owner(-4), make_owner(30))
            .is_err_and(|err| err.what() == "lower failed")
        && exercise_template_codecs()
}

// This runs inside each worker's reentrant call. The last, immovable node
// must be released even if the first prepare or the intervening lift fails.
fn exercise_template_codecs() -> bool {
    use ffi::{make_instance_handle, make_move_only, make_stable_node, select_stable};
    let live = ffi::stable_node_live();
    for (value, key, id, expected) in [
        (None, 0, 17, Err("null scoped owner")),
        (Some(7), 0, 17, Err("nonpositive key")),
        (Some(6), 7, 17, Err("key mismatch")),
        (Some(7), 7, -1, Err("negative node id")),
        (Some(7), 7, 17, Ok(17)),
    ] {
        let before = ffi::stable_node_constructions();
        let result = select_stable(
            value.map_or_else(cxx::UniquePtr::null, make_move_only),
            key,
            make_instance_handle(7),
            make_stable_node(id),
        );
        if result.as_ref().copied().map_err(cxx::Exception::what) != expected
            || ffi::stable_node_live() != live
            || ffi::stable_node_constructions() != before + 1
        {
            return false;
        }
    }
    true
}

#[cxx::bridge(namespace = "demo")]
pub mod ffi {
    struct OptInt {
        present: bool,
        value: i32,
    }

    struct TextReport {
        length: u32,
        hash: u64,
        alive: bool,
    }

    struct SliceReport {
        length: u32,
        hash: u64,
        alive: bool,
    }

    #[derive(Debug)]
    enum TextKind {
        Empty,
        Nonempty,
    }

    extern "Rust" {
        fn reenter_scoped_pair() -> bool;

        type Closure;

        fn call_closure(closure: &Closure, n: i32) -> i32;
    }

    unsafe extern "C++" {
        include!("demo/types.hpp");
        include!("rust/cxx_codec.h");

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

        // O2a: a borrowed native std::optional<StableNode>, represented by a
        // named instance of the std::optional template.
        type StableNode;
        type OptionalStore;
        #[namespace = "std"]
        #[cxx_template]
        type optional<T>;
        #[cxx_instance(optional<StableNode>)]
        type Opt;

        fn make_optional_store(present: bool, id: i32) -> UniquePtr<OptionalStore>;
        fn get(self: &OptionalStore) -> &Opt;
        fn reset(self: Pin<&mut OptionalStore>);
        fn id(self: &StableNode) -> i32;
        fn optional_same(store: &OptionalStore, opt: &Opt) -> bool;
        fn optional_ptr(opt: &Opt) -> *const StableNode;
        fn stable_node_constructions() -> usize;
        fn stable_node_copies() -> usize;
        fn stable_node_moves() -> usize;
        fn stable_node_live() -> usize;

        // The opaque element used with the built-in CxxOptional<T> in the
        // second bridge module. Defining the element operation here lets that
        // module reference the same type and owner without re-emitting them.
        type OptionalNode;

        #[cxx_return(via = "demo::OptIntCodec")]
        fn take_number(opt: Pin<&mut CxxOptional<i32>>) -> Result<OptInt>;
        #[cxx_return(via = "demo::OptIntCodec")]
        fn replace_number(opt: Pin<&mut CxxOptional<i32>>, n: i32) -> Result<OptInt>;
        fn swap_numbers(a: Pin<&mut CxxOptional<i32>>, b: Pin<&mut CxxOptional<i32>>);

        // Codec lifetime observation and the explicit C++ shim that keeps
        // storage alive for the target call and result copy.
        type LivingOwner;
        fn id(self: &LivingOwner) -> i32;
        fn make_owner(id: i32) -> UniquePtr<LivingOwner>;
        fn owner_live() -> usize;
        fn owner_destroyed() -> usize;
        fn owner_target_calls() -> usize;

        #[cxx_arg(name = "owner", via = "demo::ObserveCodec")]
        fn observe_codec_target(owner: UniquePtr<LivingOwner>) -> Result<bool>;

        #[cxx_arg(name = "owner", via = "demo::ObserveCodec")]
        fn observe_codec_throws(owner: UniquePtr<LivingOwner>) -> Result<bool>;

        #[cxx_arg(name = "owner", via = "demo::ObserveCodec")]
        #[cxx_arg(name = "second", via = "demo::FailingCounterCodec")]
        fn observe_pair(owner: UniquePtr<LivingOwner>, second: u32) -> Result<bool>;

        #[cxx_return(via = "demo::ThrowingTicketCodec")]
        #[cxx_arg(name = "owner", via = "demo::ObserveCodec")]
        fn observe_lower_throws(owner: UniquePtr<LivingOwner>) -> Result<u32>;

        // The C++ result borrows the second storage until lower copies it.
        // The unconverted third owner must survive a failure in either adapter.
        #[cxx_return(via = demo::OwnerCodec)]
        #[cxx_arg(name = second, via = demo::ScopedOwner<LivingOwner>, scoped)]
        #[cxx_arg(name = first, via = demo::ScopedOwner<LivingOwner>, scoped)]
        fn scoped_pair(
            first: UniquePtr<LivingOwner>,
            second: UniquePtr<LivingOwner>,
            tail: UniquePtr<LivingOwner>,
        ) -> Result<UniquePtr<LivingOwner>>;

        #[cxx_name = "scoped_pair"]
        #[cxx_return(via = "demo::OwnerCodec")]
        #[cxx_arg(name = "second", via = "demo::OwnerCodec::CxxScoped", scoped)]
        #[cxx_arg(name = "first", via = "demo::OwnerCodec::CxxScoped", scoped)]
        fn legacy_scoped_pair(
            first: UniquePtr<LivingOwner>,
            second: UniquePtr<LivingOwner>,
            tail: UniquePtr<LivingOwner>,
        ) -> Result<UniquePtr<LivingOwner>>;

        // The native reference is copied to a scalar before the last owner dies.
        fn make_stable_node(id: i32) -> UniquePtr<StableNode>;
        #[cxx_arg(name = value, via = demo::ScopedOwner<MoveOnly>, scoped)]
        #[cxx_arg(name = key, via = demo::Positive<rust::codec::Identity<i32>>)]
        #[cxx_arg(name = handle, via = demo::ScopedOwner<NodeHandle>, scoped)]
        #[cxx_arg(name = node, via = demo::ScopedOwner<StableNode>, scoped)]
        #[cxx_return(via = demo::ReadId<StableNode>)]
        fn select_stable(
            value: UniquePtr<MoveOnly>,
            key: i32,
            handle: UniquePtr<NodeHandle>,
            node: UniquePtr<StableNode>,
        ) -> Result<i32>;

        fn take_scoped_trace() -> String;
        fn check_owner_moves() -> Result<()>;

        #[cxx_arg(name = "text", via = "demo::TextCodec", scoped)]
        #[cxx_return(via = "demo::TextCodec")]
        fn scoped_text(text: String) -> Result<String>;

        // The C++ alias adds top-level const to the Rust return slot type.
        #[cxx_name = "TextKindAlias"]
        type TextKind;
        #[cxx_arg(name = text, via = demo::TextCodec, scoped)]
        fn scoped_text_kind(text: String) -> Result<TextKind>;

        fn observe_safe(owner: UniquePtr<LivingOwner>) -> Result<bool>;
        fn observe_safe_throws(owner: UniquePtr<LivingOwner>) -> Result<bool>;

        fn safe_text_observe(value: String) -> Result<TextReport>;
        fn safe_text_copy(value: String) -> Result<String>;
        fn safe_slice_observe(slice: &[u8]) -> Result<SliceReport>;
        fn safe_vec_observe(value: Vec<u8>) -> Result<SliceReport>;
    }

    impl CxxOptional<OptionalNode> {}
    impl CxxVector<CxxOptional<OptionalNode>> {}
    impl UniquePtr<CxxOptional<OptionalNode>> {}
}

/// Projects the element reference out of a borrowed `std::optional`.
///
/// `optional_ptr` is a private helper that returns the address of the inline
/// element or null; it never constructs, copies or moves the element.
///
/// # Safety contract
///
/// The projection is valid for the borrow `'a` because the element is stored
/// inline in `opt`, which is borrowed immutably for `'a`. The owning `Store`
/// must stay alive and must not be reset, written or invalidated through an
/// external alias or a reentrant callback while the returned reference is in
/// use. Safe Rust access through `OptionalStore` upholds this: mutating
/// operations require `Pin<&mut OptionalStore>`, so they cannot run while `'a`
/// is borrowed, and no API constructs a store-backed optional from a temporary.
pub fn get_node<'a>(opt: &'a ffi::Opt) -> Option<&'a ffi::StableNode> {
    // Safety: the pointer comes from the container borrowed for `'a`; it is
    // null only when the container is empty. The C++ side never lets the
    // element escape this container.
    unsafe { ffi::optional_ptr(opt).as_ref() }
}
