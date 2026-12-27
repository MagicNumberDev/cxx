#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxVector<CxxOptional<Node>>>;
        fn invalidate(v: Pin<&mut CxxVector<CxxOptional<Node>>>);
    }
}

fn main() {
    let mut owner = ffi::make();
    let node = owner.get(0).unwrap().as_ref().unwrap();
    ffi::invalidate(owner.pin_mut());
    drop(owner);
    std::hint::black_box(node);
}
