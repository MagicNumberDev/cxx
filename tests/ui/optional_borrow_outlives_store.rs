#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/types.hpp");

        type StableNode;
        type OptionalStore;

        #[namespace = "std"]
        #[cxx_template]
        type optional<T>;

        #[cxx_instance(optional<StableNode>)]
        type Opt;

        fn make_optional_store(present: bool, id: i32) -> UniquePtr<OptionalStore>;
        fn get(self: &OptionalStore) -> &Opt;
        fn optional_ptr(opt: &Opt) -> *const StableNode;
    }
}

fn get_node<'a>(opt: &'a ffi::Opt) -> Option<&'a ffi::StableNode> {
    unsafe { ffi::optional_ptr(opt).as_ref() }
}

fn main() {
    let node = {
        let store = ffi::make_optional_store(true, 1);
        get_node(store.get())
    };
    let _ = node;
}
