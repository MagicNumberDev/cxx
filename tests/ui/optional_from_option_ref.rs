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
        fn optional_same(store: &OptionalStore, opt: &Opt) -> bool;
    }
}

fn main() {
    let store = ffi::make_optional_store(true, 1);
    let node: Option<&ffi::StableNode> = None;
    let _ = ffi::optional_same(&store, node);
}
