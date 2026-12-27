#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxVector<CxxOptional<Node>>>;
    }
}

fn main() {
    let mut owner = ffi::make();
    owner.pin_mut().reserve(1);
    owner.pin_mut().index_mut(0);
    unsafe { owner.pin_mut().try_reserve(1) }.unwrap();
}
