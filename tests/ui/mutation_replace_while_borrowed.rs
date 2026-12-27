#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxVector<CxxOptional<Node>>>;
        fn replace(slots: Pin<&mut CxxVector<CxxOptional<Node>>>);
    }
}

fn main() {
    let mut owner = ffi::make();
    let node = owner.get(0).unwrap().as_ref().unwrap();
    ffi::replace(owner.pin_mut());
    std::hint::black_box(node);
}
