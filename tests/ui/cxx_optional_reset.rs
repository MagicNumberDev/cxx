#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxOptional<Node>>;
        fn reset(opt: Pin<&mut CxxOptional<Node>>);
    }
}

fn main() {
    let mut owned = ffi::make();
    let node = owned.as_ref().unwrap().as_ref();
    ffi::reset(owned.pin_mut());
    assert!(node.is_some());
}
