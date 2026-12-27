//! Downstream codecs and built-in adapters share the same template syntax.
use cxx::{SharedPtr, UniquePtr};

#[cxx::bridge(namespace = "open_codec")]
#[cxx_alias(Rows = CxxVector<CxxOptional<Item>>)]
mod ffi {
    #[derive(Debug)]
    struct Stats {
        created: usize,
        moves: usize,
        destroyed: usize,
        released: usize,
        attempts: usize,
        frees: usize,
        calls: usize,
    }

    unsafe extern "C++" {
        include!("demo/open_codec.hpp");

        #[namespace = "open_codec::model"]
        #[cxx_name = "Parcel"]
        type Item;
        fn number(item: &Item) -> i32;
        fn take_stats() -> Stats;
        fn fail_next_allocation();

        #[cxx_return(via = rust::codec::OptionalOwned<Item>)]
        fn make_item(id: i32) -> Result<UniquePtr<Item>>;
        #[cxx_arg(name = "item", via = rust::codec::OptionalOwned<Item>)]
        #[cxx_return(via = rust::codec::OptionalOwned<Item>)]
        fn pass_item(item: UniquePtr<Item>, fail: bool) -> Result<UniquePtr<Item>>;

        #[cxx_arg(name = "item", via = rust::codec::OptionalOwned<Item>)]
        #[cxx_return(via = rust::codec::UniqueValue<CxxOptional<Item>>)]
        fn pack(item: UniquePtr<Item>) -> Result<UniquePtr<CxxOptional<Item>>>;
        #[cxx_arg(name = "item", via = rust::codec::UniqueValue<CxxOptional<Item>>)]
        #[cxx_return(via = rust::codec::OptionalOwned<Item>)]
        fn unpack(item: UniquePtr<CxxOptional<Item>>) -> Result<UniquePtr<Item>>;
        #[cxx_arg(name = "item", via = rust::codec::OptionalOwned<CxxOptional<Item>>)]
        #[cxx_return(via = rust::codec::OptionalOwned<CxxOptional<Item>>)]
        fn nested(item: UniquePtr<CxxOptional<Item>>) -> Result<UniquePtr<CxxOptional<Item>>>;

        #[cxx_return(via = rust::codec::UniqueValue<CxxVector<CxxOptional<Item>>>)]
        fn make_rows(empty: bool) -> Result<UniquePtr<CxxVector<CxxOptional<Item>>>>;
        #[cxx_arg(name = "rows", via = rust::codec::UniqueValue<CxxVector<CxxOptional<Item>>>)]
        #[cxx_return(via = rust::codec::UniqueValue<CxxVector<CxxOptional<Item>>>)]
        fn pass_rows(
            rows: UniquePtr<CxxVector<CxxOptional<Item>>>,
        ) -> Result<UniquePtr<CxxVector<CxxOptional<Item>>>>;

        #[cxx_arg(name = "item", via = open_codec::Checked)]
        #[cxx_return(via = "open_codec::Checked")]
        fn checked(item: i32) -> Result<i32>;
        #[cxx_arg(name = "items", via = rust::codec::Vector<open_codec::Checked>)]
        #[cxx_return(via = rust::codec::Vector<open_codec::Checked>)]
        fn batch(items: Vec<i32>, tail: UniquePtr<Item>) -> Result<Vec<i32>>;

        #[cxx_template]
        type Fixed<T>;
        #[cxx_instance(Fixed<i32>)]
        type FixedKey;
        #[cxx_return(via = open_codec::Share<FixedKey>)]
        fn make_key(id: i32) -> Result<SharedPtr<FixedKey>>;
        #[cxx_arg(name = "key", via = open_codec::Share<FixedKey>)]
        fn read_key(key: SharedPtr<FixedKey>) -> Result<i32>;
        #[cxx_return(via = open_codec::Share<CxxString>)]
        fn make_text() -> Result<SharedPtr<CxxString>>;
        #[cxx_arg(name = "text", via = open_codec::Share<CxxString>)]
        fn text_size(text: SharedPtr<CxxString>) -> Result<usize>;

        #[cxx_arg(
            name = "numbers",
            via = open_codec::Wrap<
                rust::codec::Optional<rust::codec::Vector<rust::codec::Identity<i32>>>
            >
        )]
        #[cxx_return(
            via = open_codec::Wrap<
                rust::codec::Optional<rust::codec::Vector<rust::codec::Identity<i32>>>
            >
        )]
        fn reverse_numbers(numbers: Option<Vec<i32>>) -> Result<Option<Vec<i32>>>;

        #[cxx_arg(name = "flag", via = open_codec::Decode<u8>)]
        #[cxx_return(via = open_codec::Encode<u16>)]
        fn invert(flag: u8) -> Result<u16>;
        #[cxx_arg(
            name = "values",
            via = rust::codec::Optional<rust::codec::Vector<open_codec::Decode<u16>>>
        )]
        #[cxx_return(via = rust::codec::Optional<rust::codec::Vector<open_codec::Encode<u8>>>)]
        fn flags(values: Option<Vec<u16>>) -> Result<Option<Vec<u8>>>;
    }
}

// Each constructed object, including each moved-from object, must be destroyed.
// Only the final owner of a payload can release it. Sample after all Rust drops.
#[track_caller]
fn balanced(payloads: usize, calls: usize, attempts: usize, frees: usize) -> usize {
    let s = ffi::take_stats();
    assert_eq!(s.created, payloads, "{s:?}");
    assert_eq!(s.released, payloads, "{s:?}");
    assert_eq!(s.destroyed, s.created + s.moves, "{s:?}");
    assert_eq!(s.calls, calls, "{s:?}");
    assert_eq!((s.attempts, s.frees), (attempts, frees), "{s:?}");
    s.moves
}

fn exercise_owned() {
    // Arm the failure before the empty round trip. The very next nonempty
    // lower must still observe it, and must not turn a failed new into None.
    ffi::fail_next_allocation();
    assert!(ffi::pass_item(UniquePtr::null(), false).unwrap().is_null());
    assert_eq!(balanced(0, 1, 0, 0), 0);
    assert!(ffi::make_item(1).is_err()); // bad_alloc::what() is implementation-defined.
    assert_eq!(balanced(1, 0, 1, 0), 0);

    let item = ffi::make_item(42).unwrap();
    let item = ffi::pass_item(item, false).unwrap();
    assert_eq!(ffi::number(&item), 42);
    drop(item);
    // Factory lower, lift, by-value argument, return, final lower.
    assert_eq!(balanced(1, 1, 2, 2), 5);

    let item = ffi::make_item(43).unwrap();
    let error = ffi::pass_item(item, true).err().unwrap();
    assert_eq!(error.what(), "parcel target");
    assert_eq!(balanced(1, 1, 1, 1), 3);

    let item = ffi::make_item(44).unwrap();
    ffi::fail_next_allocation();
    assert!(ffi::pass_item(item, false).is_err());
    assert_eq!(balanced(1, 1, 2, 1), 4);
}

fn exercise_nested() {
    // Same Rust pointer type, two distinct contracts for a null pointer.
    assert!(ffi::nested(UniquePtr::null()).unwrap().is_null());
    let error = ffi::unpack(UniquePtr::null()).err().unwrap();
    assert_eq!(error.what(), "UniqueValue requires a non-null owner");
    let empty = ffi::pack(UniquePtr::null()).unwrap();
    assert!(empty.as_ref().unwrap().is_none());
    let empty = ffi::nested(empty).unwrap();
    assert!(empty.as_ref().unwrap().is_none());
    assert!(ffi::unpack(empty).unwrap().is_null());
    assert_eq!(balanced(0, 0, 0, 0), 0);

    let full = ffi::pack(ffi::make_item(0).unwrap()).unwrap();
    let full = ffi::nested(full).unwrap();
    assert_eq!(ffi::number(full.as_ref().unwrap().as_ref().unwrap()), 0);
    assert_eq!(ffi::number(&ffi::unpack(full).unwrap()), 0);
    balanced(1, 0, 2, 2);

    let empty = ffi::pass_rows(ffi::make_rows(true).unwrap()).unwrap();
    assert!(empty.as_ref().unwrap().is_empty());
    let rows = ffi::make_rows(false).unwrap();
    let address = |rows: &ffi::Rows| std::ptr::from_ref(rows.get(1).unwrap().as_ref().unwrap());
    let before = address(&rows);
    let rows = ffi::pass_rows(rows).unwrap();
    assert!(rows.get(0).unwrap().is_none());
    assert_eq!(address(&rows), before);
    assert_eq!(ffi::number(rows.get(1).unwrap().as_ref().unwrap()), 37);
    drop(rows);
    assert_eq!(balanced(1, 0, 0, 0), 0);
}

fn exercise_user_codecs() {
    assert_eq!(ffi::checked(7).unwrap(), 7);
    balanced(1, 0, 0, 0);
    // Fail in the middle of each direction. A later, unadapted argument
    // must be owned before the first lift, even if the target never runs.
    for (id, error, payloads, calls) in [(-1, "parcel lift", 2, 0), (-2, "parcel lower", 4, 1)] {
        let tail = ffi::make_item(4).unwrap();
        let err = ffi::batch(vec![1, id, 3], tail).unwrap_err();
        assert_eq!(err.what(), error);
        balanced(payloads, calls, 1, 1);
    }
    let tail = ffi::make_item(4).unwrap();
    assert_eq!(ffi::batch(vec![1, 2, 3], tail).unwrap(), [1, 2, 3, 4]);
    balanced(4, 1, 1, 1);

    let key = ffi::make_key(91).unwrap();
    assert_eq!(ffi::read_key(key).unwrap(), 91);
    assert_eq!(
        ffi::read_key(SharedPtr::null()).unwrap_err().what(),
        "missing shared value"
    );
    let text = ffi::make_text().unwrap();
    assert_eq!(text.as_bytes(), b"a\0b");
    assert_eq!(ffi::text_size(text).unwrap(), 3);

    assert_eq!(ffi::reverse_numbers(None).unwrap(), None);
    assert_eq!(ffi::reverse_numbers(Some(vec![])).unwrap(), Some(vec![]));
    let numbers = vec![i32::MIN, 0, i32::MAX];
    assert_eq!(
        ffi::reverse_numbers(Some(numbers)).unwrap(),
        Some(vec![i32::MAX, 0, i32::MIN])
    );
    assert_eq!(ffi::invert(0).unwrap(), 1);
    assert_eq!(ffi::invert(7).unwrap(), 0);
    assert_eq!(ffi::flags(None).unwrap(), None);
    assert_eq!(ffi::flags(Some(vec![])).unwrap(), Some(vec![]));
    assert_eq!(
        ffi::flags(Some(vec![0, 1, 256, u16::MAX])).unwrap(),
        Some(vec![0, 1, 1, 1])
    );
}

pub fn exercise() {
    exercise_owned();
    exercise_nested();
    exercise_user_codecs();
}
