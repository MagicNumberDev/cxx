#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxOptional<Node>>;
        fn project_node(opt: Pin<&mut CxxOptional<Node>>) -> *mut Node;
        fn reset_node(opt: Pin<&mut CxxOptional<Node>>);
    }
}

fn as_pin_mut<'a>(
    opt: std::pin::Pin<&'a mut cxx::CxxOptional<ffi::Node>>,
) -> Option<std::pin::Pin<&'a mut ffi::Node>> {
    unsafe {
        ffi::project_node(opt)
            .as_mut()
            .map(|node| std::pin::Pin::new_unchecked(node))
    }
}

fn main() {
    let mut owner = ffi::make();
    let projected = as_pin_mut(owner.pin_mut()).unwrap();
    ffi::reset_node(owner.pin_mut());
    drop(projected);
}
