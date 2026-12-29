#![deny(warnings)] // Check that expansion of `cxx::bridge` doesn't trigger warnings.

pub struct OpaqueRust(pub i32);

pub struct Transform(Box<dyn Fn(i32) -> i32 + Send + Sync>);

impl Transform {
    pub fn new(f: impl Fn(i32) -> i32 + Send + Sync + 'static) -> Self {
        Transform(Box::new(f))
    }
}

fn call(transform: &Transform, n: i32) -> i32 {
    (transform.0)(n)
}

#[cxx::bridge(namespace = "tests")]
pub mod ffi {
    struct Job {
        raw: u32,
    }

    unsafe extern "C++" {
        include!("tests/ffi/tests.h");

        type C = crate::ffi::C;

        fn c_upgrade_arc(value: Weak<OpaqueRust>) -> Option<Arc<OpaqueRust>>;
        fn c_take_unique_ptr(c: UniquePtr<C>);
        fn c_lifetime_elision_member_fn(self: &C) -> &CxxVector<u8>;
        fn c_lifetime_elision_fn(c: &C) -> &CxxVector<u8>;
    }

    extern "Rust" {
        #[derive(ExternType)]
        type OpaqueRust;
    }

    impl Vec<Job> {}
    impl Box<OpaqueRust> {}
    impl Vec<OpaqueRust> {}
    impl Vec<Box<OpaqueRust>> {}
}

#[cxx::bridge(namespace = "tests")]
pub mod ffi2 {
    unsafe extern "C++" {
        include!("tests/ffi/tests.h");

        type D = crate::other::D;
        type E = crate::other::E;
        #[namespace = "F"]
        type F = crate::other::f::F;
        #[namespace = "G"]
        type G = crate::other::G;

        #[namespace = "H"]
        type H;

        fn c_take_trivial_ptr(d: UniquePtr<D>);
        fn c_take_trivial_ref(d: &D);
        fn c_take_trivial_mut_ref(d: &mut D);
        fn c_take_trivial_pin_ref(d: Pin<&D>);
        fn c_take_trivial_pin_mut_ref(d: Pin<&mut D>);
        fn c_take_trivial_ref_method(self: &D);
        fn c_take_trivial_mut_ref_method(self: &mut D);
        fn c_take_trivial(d: D);
        fn c_take_trivial_ns_ptr(g: UniquePtr<G>);
        fn c_take_trivial_ns_ref(g: &G);
        fn c_take_trivial_ns(g: G);
        fn c_take_opaque_ptr(e: UniquePtr<E>);
        fn c_take_opaque_ref(e: &E);
        fn c_take_opaque_ref_method(self: &E);
        fn c_take_opaque_mut_ref_method(self: Pin<&mut E>);
        fn c_take_opaque_ns_ptr(e: UniquePtr<F>);
        fn c_take_opaque_ns_ref(e: &F);
        fn c_return_trivial_ptr() -> UniquePtr<D>;
        fn c_return_trivial() -> D;
        fn c_return_trivial_ns_ptr() -> UniquePtr<G>;
        fn c_return_trivial_ns() -> G;
        fn c_return_opaque_ptr() -> UniquePtr<E>;
        fn c_return_opaque_mut_pin(e: Pin<&mut E>) -> Pin<&mut E>;
        fn c_return_ns_opaque_ptr() -> UniquePtr<F>;
        fn c_return_ns_unique_ptr() -> UniquePtr<H>;
        fn c_take_ref_ns_c(h: &H);

        #[namespace = "other"]
        fn ns_c_take_trivial(d: D);
        #[namespace = "other"]
        fn ns_c_return_trivial() -> D;

        #[namespace = "I"]
        type I;

        fn get(self: &I) -> u32;

        #[namespace = "I"]
        fn ns_c_return_unique_ptr_ns() -> UniquePtr<I>;
    }

    impl UniquePtr<D> {}
    impl UniquePtr<E> {}
    impl UniquePtr<F> {}
    impl UniquePtr<G> {}
}

// Named instances of C++ class templates. `HandleOfNode` and friends are
// local Rust names for `tests::Handle<tests::C>` and so on; the header has no
// declaration under any of these names.
#[cxx::bridge(namespace = "tests")]
pub mod templates {
    unsafe extern "C++" {
        include!("tests/ffi/tests.h");

        // The argument of the instances below. Its C++ name is what identifies
        // the instance, so the local name may differ from the one in `ffi`.
        #[cxx_name = "C"]
        type Node = crate::ffi::C;

        #[cxx_template]
        type Handle<T>;

        #[cxx_template]
        type Pair<T, U>;

        #[cxx_instance(Handle<Node>)]
        type HandleOfNode;

        #[cxx_instance(Handle<HandleOfNode>)]
        type HandleOfHandleOfNode;

        #[cxx_instance(Pair<HandleOfNode, HandleOfHandleOfNode>)]
        type PairOfHandles;

        fn c_template_live_handles() -> usize;
        fn c_template_handle_value(handle: &HandleOfNode) -> usize;
        fn c_template_handle_set(handle: Pin<&mut HandleOfNode>, value: usize) -> usize;
        fn c_template_make_handle(value: usize) -> UniquePtr<HandleOfNode>;
        fn c_template_take_handle(handle: UniquePtr<HandleOfNode>) -> usize;
        fn c_template_nested_value(pair: &PairOfHandles) -> usize;
        fn c_template_make_nested(value: usize) -> UniquePtr<PairOfHandles>;

        // C++-created owning functions called from Rust.
        type CxxFunction;
        type CxxHandleFunction;

        fn c_cxx_fn_make(offset: i32) -> UniquePtr<CxxFunction>;
        fn c_cxx_fn_make_empty() -> UniquePtr<CxxFunction>;
        fn c_cxx_fn_make_throws() -> UniquePtr<CxxFunction>;
        fn c_cxx_fn_call(function: &CxxFunction, n: i32) -> Result<i32>;
        fn c_cxx_fn_try_clone(function: &CxxFunction) -> Result<UniquePtr<CxxFunction>>;
        fn c_cxx_fn_clone_optional(function: &CxxFunction) -> UniquePtr<CxxFunction>;
        fn c_cxx_fn_has_value(function: &CxxFunction) -> bool;

        fn c_handle_fn_make() -> UniquePtr<CxxHandleFunction>;
        fn c_handle_fn_make_empty() -> UniquePtr<CxxHandleFunction>;
        fn c_handle_fn_make_throws() -> UniquePtr<CxxHandleFunction>;
        fn c_handle_fn_call(
            function: &CxxHandleFunction,
            handle: &HandleOfNode,
            n: i32,
        ) -> Result<()>;
        fn c_handle_fn_has_value(function: &CxxHandleFunction) -> bool;
        fn c_handle_fn_last_handle() -> usize;
        fn c_handle_fn_last_n() -> i32;
    }

    extern "Rust" {
        fn r_template_take_handle(handle: UniquePtr<HandleOfNode>) -> usize;
        fn r_template_make_handle(value: usize) -> UniquePtr<HandleOfNode>;
    }
}

pub fn r_template_take_handle(handle: cxx::UniquePtr<templates::HandleOfNode>) -> usize {
    templates::c_template_handle_value(&handle)
}

pub fn r_template_make_handle(value: usize) -> cxx::UniquePtr<templates::HandleOfNode> {
    templates::c_template_make_handle(value)
}

// Native return conversion: the C++ functions return `NativeBox<Node>`, and
// the bridge declares the owning pointer type that each codec lowers it into.
#[cxx::bridge(namespace = "tests")]
pub mod native_return {
    unsafe extern "C++" {
        include!("tests/ffi/tests.h");

        #[cxx_name = "Node"]
        type NativeNode;
        fn value(self: &NativeNode) -> usize;

        #[cxx_template]
        type NativeBox<T>;

        #[cxx_instance(NativeBox<NativeNode>)]
        type NodeBox;

        type NativeSource;

        fn c_native_live() -> usize;
        fn c_native_lower_calls() -> usize;
        fn c_native_shared_use_count() -> usize;
        fn c_native_shared_expired() -> bool;
        fn c_native_make_source(base: usize) -> UniquePtr<NativeSource>;

        #[cxx_return(native = NodeBox, via = "tests::SharedNodeCodec")]
        fn c_native_make_shared(id: u32) -> Result<SharedPtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::UniqueNodeCodec")]
        fn c_native_make_unique(id: u32) -> Result<UniquePtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::SharedNodeCodec")]
        fn c_native_make_shared_throws(id: u32) -> Result<SharedPtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::ThrowingNodeCodec")]
        fn c_native_make_shared_lower_throws(id: u32) -> Result<SharedPtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::SharedNodeCodec")]
        fn c_native_make_shared_non_std_throws(id: u32) -> Result<SharedPtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::SharedNodeCodec")]
        fn lookup(self: &NativeSource, id: u32) -> Result<SharedPtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::UniqueNodeCodec")]
        fn lookup_unique(self: &NativeSource, id: u32) -> Result<UniquePtr<NativeNode>>;

        #[cxx_return(native = NodeBox, via = "tests::SharedNodeCodec")]
        fn lookup_throws(self: &NativeSource, id: u32) -> Result<SharedPtr<NativeNode>>;
    }
}

// Native argument conversion: the C++ function takes `ArgBox<ArgNode>`, and
// the bridge declares the owning pointer type that each codec lifts into it.
#[cxx::bridge(namespace = "tests")]
pub mod native_arg {
    unsafe extern "C++" {
        include!("tests/ffi/tests.h");

        type ArgNode;
        fn value(self: &ArgNode) -> usize;

        #[cxx_template]
        type ArgBox<T>;

        #[cxx_instance(ArgBox<ArgNode>)]
        type ArgNodeBox;

        fn c_arg_live() -> usize;
        fn c_arg_node_live() -> usize;
        fn c_arg_lift_use_count() -> usize;
        fn c_arg_target_calls() -> usize;
        fn c_arg_last_overload() -> usize;
        fn c_arg_last_id() -> usize;
        fn c_arg_pair_first() -> usize;
        fn c_arg_pair_second() -> usize;
        fn c_arg_shared_expired() -> bool;

        fn c_arg_make_shared(id: u32) -> SharedPtr<ArgNode>;
        fn c_arg_make_unique(id: u32) -> UniquePtr<ArgNode>;

        // `c_arg_save` has a native `ArgBox<ArgNode>` overload and a
        // `std::shared_ptr<ArgNode>` overload. The converted declaration must
        // bind the former and the plain one the latter.
        #[cxx_arg(name = "node", native = ArgNodeBox, via = "tests::SharedArgCodec")]
        fn c_arg_save(node: SharedPtr<ArgNode>) -> Result<()>;

        #[cxx_name = "c_arg_save"]
        fn c_arg_save_shared(node: SharedPtr<ArgNode>) -> Result<()>;

        #[cxx_arg(name = "node", native = ArgNodeBox, via = "tests::SharedArgCodec")]
        fn c_arg_save_throws(node: SharedPtr<ArgNode>) -> Result<()>;

        #[cxx_arg(name = "first", native = ArgNodeBox, via = "tests::ThrowingFirstArgCodec")]
        #[cxx_arg(name = "second", native = ArgNodeBox, via = "tests::ThrowingSecondArgCodec")]
        fn c_arg_pair(first: SharedPtr<ArgNode>, second: UniquePtr<ArgNode>) -> Result<()>;

        #[cxx_arg(name = "node", native = ArgNodeBox, via = "tests::AllowNullArgCodec")]
        fn c_arg_allow_null(node: SharedPtr<ArgNode>) -> Result<()>;

        #[cxx_arg(name = "node", native = ArgNodeBox, via = "tests::DenyNullArgCodec")]
        fn c_arg_deny_null(node: SharedPtr<ArgNode>) -> Result<()>;

        #[cxx_return(native = ArgNodeBox, via = "tests::ArgReturnCodec")]
        #[cxx_arg(name = "node", native = ArgNodeBox, via = "tests::SharedArgCodec")]
        fn c_arg_roundtrip(node: SharedPtr<ArgNode>) -> Result<SharedPtr<ArgNode>>;

        #[cxx_return(native = ArgNodeBox, via = "tests::ThrowingLowerArgCodec")]
        #[cxx_arg(name = "node", native = ArgNodeBox, via = "tests::SharedArgCodec")]
        fn c_arg_lower_throws(node: SharedPtr<ArgNode>) -> Result<SharedPtr<ArgNode>>;

        // Reference-valued codecs pass lvalue references through to the
        // overload that takes a reference; rvalue-reference Native is rejected
        // by the generated static assertion.
        #[cxx_arg(name = "value", via = "tests::MutableRefArgCodec")]
        fn c_arg_ref_target(value: u32) -> Result<()>;

        #[cxx_arg(name = "value", via = "tests::MutableRefArgCodec")]
        fn c_arg_ref_target_throws(value: u32) -> Result<()>;

        #[cxx_arg(name = "value", via = "tests::ConstRefArgCodec")]
        fn c_arg_const_ref_target(value: u32) -> Result<i32>;

        #[cxx_arg(name = "value", via = "tests::ThrowingRefArgCodec")]
        fn c_arg_ref_lift_throws(value: u32) -> Result<()>;

        fn c_arg_ref_slot() -> i32;
        fn c_arg_ref_address_matches() -> usize;
        fn c_arg_ref_overload() -> usize;
        fn c_arg_lower_address_matches() -> usize;

        #[cxx_return(via = "tests::ConstRefArgReturnCodec")]
        fn c_arg_ref_return_const(value: u32) -> Result<i32>;

        #[cxx_return(via = "tests::MutableRefArgReturnCodec")]
        fn c_arg_ref_return_mut(value: u32) -> Result<i32>;
    }

    impl WeakPtr<ArgNode> {}
}

// Owning callbacks: a C++ function takes `std::function<int32_t(int32_t)>`,
// the bridge declares `Box<Transform>`, and `TransformFn::lift` wraps the box
// in a shared_ptr captured by the lambda.
#[cxx::bridge(namespace = "tests")]
pub mod callback {
    extern "Rust" {
        type Transform;

        fn call(transform: &Transform, n: i32) -> i32;
    }

    unsafe extern "C++" {
        include!("tests/ffi/tests.h");

        #[cxx_arg(name = "transform", via = "tests::TransformFn")]
        fn c_callback_install(transform: Box<Transform>) -> Result<()>;

        #[cxx_arg(name = "transform", via = "tests::TransformFn")]
        fn c_callback_replace(transform: Box<Transform>) -> Result<()>;

        #[cxx_arg(name = "transform", via = "tests::TransformFn")]
        fn c_callback_install_throws(transform: Box<Transform>) -> Result<()>;

        fn c_callback_copy_saved();
        fn c_callback_invoke(n: i32) -> Result<i32>;
        fn c_callback_invoke_copy(n: i32) -> Result<i32>;
        fn c_callback_clear();
        fn c_callback_clear_copy();
        fn c_callback_has_value() -> bool;
        fn c_callback_has_copy() -> bool;
    }
}
