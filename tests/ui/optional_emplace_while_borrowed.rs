#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxOptional<Node>>;
        fn emplace_node(opt: Pin<&mut CxxOptional<Node>>, fail: bool) -> Result<()>;
    }
}

fn main() {
    let mut owner = ffi::make();
    let node = owner.as_ref().unwrap().as_ref();
    ffi::emplace_node(owner.pin_mut(), false).unwrap();
    assert!(node.is_some());
}
