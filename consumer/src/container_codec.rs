//! Owned standard containers through the public C++17 codec header.
#[cxx::bridge(namespace = "container_codec")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/container_codec.hpp");

        #[cxx_arg(name = "flags", via = "container_codec::Flags")]
        #[cxx_return(via = "container_codec::Flags")]
        fn flip_flags(flags: Vec<bool>) -> Result<Vec<bool>>;

        #[cxx_arg(name = "values", via = "container_codec::Numbers")]
        #[cxx_return(via = "container_codec::Numbers")]
        fn reverse_numbers(values: Option<Option<Vec<i32>>>) -> Result<Option<Option<Vec<i32>>>>;

        #[cxx_arg(name = "values", via = "container_codec::Texts")]
        #[cxx_return(via = "container_codec::Texts")]
        fn echo_texts(values: Vec<String>) -> Result<Vec<String>>;
        fn target_calls() -> usize;
        fn live_elements() -> usize;
        fn dropped_elements() -> usize;

        type Tracked;
        fn tracked_text(item: &Tracked) -> &CxxString;

        #[cxx_return(via = "container_codec::NestedValue")]
        fn make_nested(
            empty: bool,
        ) -> Result<UniquePtr<CxxVector<CxxOptional<CxxVector<Tracked>>>>>;
        #[cxx_arg(name = "rows", via = "container_codec::NestedValue")]
        #[cxx_return(via = "container_codec::NestedValue")]
        fn edit_nested(
            rows: UniquePtr<CxxVector<CxxOptional<CxxVector<Tracked>>>>,
            fail: bool,
        ) -> Result<UniquePtr<CxxVector<CxxOptional<CxxVector<Tracked>>>>>;
    }
}

pub fn exercise() {
    assert!(ffi::flip_flags(Vec::new()).unwrap().is_empty());
    assert_eq!(ffi::flip_flags(vec![true, false]).unwrap(), [false, true]);

    // Preserve all three ways to carry no numbers.
    for empty in [None, Some(None), Some(Some(Vec::new()))] {
        assert_eq!(ffi::reverse_numbers(empty.clone()).unwrap(), empty);
    }
    let numbers = vec![i32::MIN, 0, i32::MAX];
    assert_eq!(
        ffi::reverse_numbers(Some(Some(numbers))).unwrap(),
        Some(Some(vec![i32::MAX, 0, i32::MIN]))
    );

    // Both failures occur after one completed conversion, with one input left.
    let calls = ffi::target_calls();
    let batch = |middle: &str| vec!["first".to_owned(), middle.to_owned(), "last".to_owned()];
    let err = ffi::echo_texts(batch("fail lift")).unwrap_err();
    assert_eq!(err.what(), "element lift failed");
    assert_eq!(ffi::target_calls(), calls);
    assert_eq!(ffi::live_elements(), 0);

    let err = ffi::echo_texts(batch("fail lower")).unwrap_err();
    assert_eq!(err.what(), "element lower failed");
    assert_eq!(ffi::target_calls(), calls + 1);
    assert_eq!(ffi::live_elements(), 0);

    let texts = batch("a\0b");
    assert_eq!(ffi::echo_texts(texts.clone()).unwrap(), texts);
    assert_eq!(ffi::target_calls(), calls + 2);
    assert_eq!(ffi::live_elements(), 0);

    exercise_nested();
}

fn exercise_nested() {
    let calls = ffi::target_calls();
    let drops = ffi::dropped_elements();
    let err = ffi::edit_nested(cxx::UniquePtr::null(), false)
        .err()
        .unwrap();
    assert_eq!(err.what(), "UniqueValue requires a non-null owner");
    assert_eq!(ffi::target_calls(), calls);
    assert_eq!(ffi::live_elements(), 0);

    // A non-null owner of an empty vector remains a valid value.
    let empty = ffi::edit_nested(ffi::make_nested(true).unwrap(), false).unwrap();
    assert!(empty.as_ref().unwrap().is_empty());
    assert_eq!(ffi::target_calls(), calls + 1);

    let rows = ffi::make_nested(false).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(ffi::live_elements(), 1);
    let slot = rows.get(2).unwrap();
    let item = slot.as_ref().unwrap().get(0).unwrap();
    assert_eq!(ffi::tracked_text(item).as_bytes(), b"before");
    // Record addresses only. Both vectors transfer their storage, so the new
    // owner must expose the original slot and move-only element in place.
    let slot_addr = std::ptr::from_ref(slot).addr();
    let item_addr = std::ptr::from_ref(item).addr();
    let rows = ffi::edit_nested(rows, false).unwrap();
    assert_eq!(ffi::target_calls(), calls + 2);
    assert!(rows.get(0).unwrap().is_none());
    assert!(rows.get(1).unwrap().as_ref().unwrap().is_empty());
    let slot = rows.get(2).unwrap();
    let item = slot.as_ref().unwrap().get(0).unwrap();
    assert_eq!(std::ptr::from_ref(slot).addr(), slot_addr);
    assert_eq!(std::ptr::from_ref(item).addr(), item_addr);
    assert_eq!(ffi::tracked_text(item).as_bytes(), b"before!");
    assert_eq!(ffi::dropped_elements(), drops);
    drop(rows);
    assert_eq!(ffi::live_elements(), 0);
    assert_eq!(ffi::dropped_elements(), drops + 1);

    let rows = ffi::make_nested(false).unwrap();
    let err = ffi::edit_nested(rows, true).err().unwrap();
    assert_eq!(err.what(), "nested target failed");
    assert_eq!(ffi::target_calls(), calls + 3);
    assert_eq!(ffi::live_elements(), 0);
    assert_eq!(ffi::dropped_elements(), drops + 2);
}
