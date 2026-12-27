#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxVector<CxxOptional<Node>>>;
    }
    #[cxx_reserve]
    impl CxxVector<CxxOptional<Node>> {}
}

fn unborrowed_reserve() {
    let mut owner = ffi::make();
    unsafe { owner.pin_mut().try_reserve(1) }.unwrap();
}

fn main() {
    unborrowed_reserve();
    let mut owner = ffi::make();
    let node = owner.get(0).unwrap().as_ref().unwrap();
    unsafe { owner.pin_mut().try_reserve(1) }.unwrap();
    std::hint::black_box(node);
}
