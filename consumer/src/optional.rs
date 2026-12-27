//! O2b: the built-in read-only `CxxOptional<T>` over a scalar, `CxxString`
//! and an immovable opaque C++ type. `OptionalNode` is the same Rust type
//! defined by the templates bridge, so both modules share one element impl.

#[cxx::bridge(namespace = "demo")]
pub mod ffi {
    unsafe extern "C++" {
        include!("demo/types.hpp");

        type OptionalNode = crate::templates::ffi::OptionalNode;
        type CxxOptionalStore;
        type NodeBatch;
        fn make_batch(tags: &[u8]) -> Result<UniquePtr<NodeBatch>>;
        fn size(self: &NodeBatch) -> usize;
        fn slots(self: &NodeBatch) -> &CxxVector<CxxOptional<OptionalNode>>;
        fn at(self: &NodeBatch, index: usize) -> Result<&CxxOptional<OptionalNode>>;

        fn make_cxx_optional_store(
            has_node: bool,
            id: i32,
            has_int: bool,
            number: i32,
            has_text: bool,
            text: &str,
        ) -> UniquePtr<CxxOptionalStore>;
        fn node(self: &CxxOptionalStore) -> &CxxOptional<OptionalNode>;
        fn number(self: &CxxOptionalStore) -> &CxxOptional<i32>;
        fn text(self: &CxxOptionalStore) -> &CxxOptional<CxxString>;
        fn id(self: &OptionalNode) -> i32;
        fn optional_same_node(store: &CxxOptionalStore, opt: &CxxOptional<OptionalNode>) -> bool;
        fn optional_same_int(store: &CxxOptionalStore, opt: &CxxOptional<i32>) -> bool;
        fn optional_same_text(store: &CxxOptionalStore, opt: &CxxOptional<CxxString>) -> bool;
        fn own_node(state: u8) -> Result<UniquePtr<CxxOptional<OptionalNode>>>;
        fn own_bytes(bytes: &[u8]) -> Result<UniquePtr<CxxOptional<CxxString>>>;
        fn own_number() -> Result<UniquePtr<CxxOptional<i32>>>;
        fn update(self: Pin<&mut OptionalNode>, id: i32);
        fn project_node(opt: Pin<&mut CxxOptional<OptionalNode>>) -> *mut OptionalNode;
        fn reset_node(opt: Pin<&mut CxxOptional<OptionalNode>>);
        fn emplace_node(opt: Pin<&mut CxxOptional<OptionalNode>>, fail: bool) -> Result<()>;
        fn node_drops() -> usize;
        fn optional_node_live() -> usize;
    }
}

pub fn exercise_ownership() {
    for bytes in [b"".as_slice(), b"a\0b", &[0xff, 0xfe]] {
        let owner = ffi::own_bytes(bytes).unwrap();
        let text = owner.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(text.as_bytes(), bytes);
        assert_eq!(text.to_str().is_ok(), std::str::from_utf8(bytes).is_ok());
    }
    let live = ffi::optional_node_live();
    let drops = ffi::node_drops();
    assert!(ffi::own_node(0).unwrap().is_null());
    let empty = ffi::own_node(1).unwrap();
    assert!(!empty.is_null() && empty.is_none());
    let owned = ffi::own_node(2).unwrap();
    let address = std::ptr::from_ref(owned.as_ref().unwrap().as_ref().unwrap());
    let moved = std::hint::black_box(owned);
    assert_eq!(
        address,
        std::ptr::from_ref(moved.as_ref().unwrap().as_ref().unwrap())
    );
    assert_eq!(live + 1, ffi::optional_node_live());
    drop(moved);
    assert_eq!(drops + 1, ffi::node_drops());
    assert!(ffi::own_node(3).is_err());
    assert_eq!(live, ffi::optional_node_live());
    assert_eq!(drops + 2, ffi::node_drops());
    assert_eq!(
        ffi::own_number().unwrap().as_ref().unwrap().as_ref(),
        Some(&42)
    );
}

fn as_pin_mut(
    opt: std::pin::Pin<&mut cxx::CxxOptional<ffi::OptionalNode>>,
) -> Option<std::pin::Pin<&mut ffi::OptionalNode>> {
    // SAFETY: only used on our factory's exclusive, unaliased allocation.
    // OptionalNode cannot move. Every invalidating operation requires this
    // same exclusive borrow and destroys the old element in place. Neither
    // projection nor update can call back or retain a pointer.
    unsafe {
        ffi::project_node(opt)
            .as_mut()
            .map(|node| std::pin::Pin::new_unchecked(node))
    }
}

pub fn exercise_mutation() {
    use crate::templates::ffi::{replace_number, swap_numbers, take_number};
    let live = ffi::optional_node_live();
    let mut node = ffi::own_node(1).unwrap();
    assert!(as_pin_mut(node.pin_mut()).is_none());
    let drops = ffi::node_drops();
    ffi::emplace_node(node.pin_mut(), false).unwrap();
    let mut projected = as_pin_mut(node.pin_mut()).unwrap();
    projected.as_mut().update(99);
    assert_eq!(projected.id(), 99);
    assert_eq!(ffi::optional_node_live(), live + 1);
    assert_eq!(ffi::node_drops(), drops);
    ffi::reset_node(node.pin_mut());
    assert!(node.is_none());
    assert_eq!(ffi::optional_node_live(), live);
    assert_eq!(ffi::node_drops(), drops + 1);

    ffi::emplace_node(node.pin_mut(), false).unwrap();
    assert_eq!(node.as_ref().unwrap().as_ref().unwrap().id(), 41);
    assert_eq!(ffi::optional_node_live(), live + 1);
    assert_eq!(ffi::node_drops(), drops + 1);
    // emplace destroys the old node, then the throwing delegating constructor
    // unwinds the newly constructed node as well.
    let err = ffi::emplace_node(node.pin_mut(), true).unwrap_err();
    assert_eq!(err.what(), "in-place construction failed");
    assert!(node.is_none());
    assert!(as_pin_mut(node.pin_mut()).is_none());
    assert_eq!(ffi::optional_node_live(), live);
    assert_eq!(ffi::node_drops(), drops + 3);
    drop(node);
    assert_eq!(ffi::node_drops(), drops + 3);

    let mut a = ffi::own_number().unwrap();
    let mut b = ffi::own_number().unwrap();
    assert_eq!(take_number(a.pin_mut()).unwrap().value, 42);
    assert!(!take_number(a.pin_mut()).unwrap().present);
    swap_numbers(a.pin_mut(), b.pin_mut());
    assert!(b.is_none());
    assert_eq!(replace_number(a.pin_mut(), -8).unwrap().value, 42);
    assert_eq!(take_number(a.pin_mut()).unwrap().value, -8);
}

pub fn exercise_batch() {
    let live = ffi::optional_node_live();
    let drops = ffi::node_drops();
    let batch = ffi::make_batch(&[0, 17, 0]).unwrap();
    assert_eq!(batch.size(), 3);
    let slots = batch.slots();
    assert_eq!(slots.len(), batch.size());
    assert!(slots.capacity() >= slots.len());
    for (i, slot) in slots.iter().enumerate() {
        assert!(std::ptr::eq(slot, batch.at(i).unwrap()));
    }
    assert!(slots.get(0).unwrap().is_none());
    let node = slots.get(1).unwrap().as_ref().unwrap();
    assert_eq!(node.id(), 17);
    assert!(slots.get(3).is_none());
    assert_eq!(ffi::optional_node_live(), live + 1);
    let ids: Vec<_> = (0..batch.size())
        .map(|i| batch.at(i).unwrap().as_ref().map(ffi::OptionalNode::id))
        .collect();
    assert_eq!(ids, [None, Some(17), None]);
    assert!(batch.at(3).is_err());
    let again = batch.at(1).unwrap().as_ref().unwrap();
    assert!(std::ptr::eq(node, again));
    assert_eq!(again.id(), 17);
    assert_eq!(ffi::optional_node_live(), live + 1);
    assert_eq!(ffi::node_drops(), drops);
    drop(batch);
    assert_eq!(ffi::node_drops(), drops + 1);
    assert!(ffi::make_batch(&[1, 2, 255, 3]).is_err());
    assert_eq!(ffi::optional_node_live(), live);
    assert_eq!(ffi::node_drops(), drops + 3);
}
