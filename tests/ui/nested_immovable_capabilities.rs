#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn make() -> UniquePtr<CxxVector<CxxOptional<Node>>>;
        fn id(self: &Node) -> i32;
    }
    impl CxxOptional<Node> {}
    impl CxxVector<CxxOptional<Node>> {}
}

fn read_only(owner: &cxx::CxxVector<cxx::CxxOptional<ffi::Node>>) -> Option<i32> {
    let _ = owner.len();
    let _ = owner.capacity();
    let _ = owner.is_empty();
    let slot = owner.get(0)?;
    let _ = std::ptr::from_ref(slot);
    let _ = slot.is_some();
    let _ = slot.is_none();
    slot.as_ref().map(ffi::Node::id)
}

fn trivial_push_pop(mut vector: std::pin::Pin<&mut cxx::CxxVector<i32>>) {
    vector.as_mut().push(1);
    let _ = vector.pop();
}

fn push_slot(
    vector: std::pin::Pin<&mut cxx::CxxVector<cxx::CxxOptional<ffi::Node>>>,
    value: cxx::CxxOptional<ffi::Node>,
) {
    vector.push(value);
}

fn pop_slot(
    vector: std::pin::Pin<&mut cxx::CxxVector<cxx::CxxOptional<ffi::Node>>>,
) -> Option<cxx::CxxOptional<ffi::Node>> {
    vector.pop()
}

fn extract_node(slot: &cxx::CxxOptional<ffi::Node>) -> ffi::Node {
    *slot.as_ref().unwrap()
}

fn main() {
    let owner = ffi::make();
    let _ = read_only(&owner);
    let mut numbers = cxx::CxxVector::<i32>::new();
    trivial_push_pop(numbers.pin_mut());
}
