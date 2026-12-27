//! Borrowed native and Rust sequences, including nested and non-contiguous
//! storage. Reads are synchronous and never copy or move elements.
use std::collections::{LinkedList, VecDeque};

#[cxx::bridge(namespace = "sequences")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/sequences.hpp");

        type Stable;
        type Sequences;

        fn id(self: &Stable) -> i32;
        fn sequences() -> UniquePtr<Sequences>;
        fn stable(t: &Sequences, empty: bool) -> &CxxList<Stable>;
        fn nested(t: &Sequences, empty: bool) -> &CxxDeque<CxxList<i64>>;
        fn stable_address(t: &Sequences, index: usize) -> *const Stable;
        fn nested_value(t: &Sequences, outer: usize, inner: usize) -> *const i64;
        fn check_rust_deque(v: &VecDeque<u64>, empty: bool) -> bool;
        fn check_rust_linked(v: &LinkedList<VecDeque<i32>>, empty: bool) -> bool;
    }

    impl CxxList<Stable> {}
    impl CxxDeque<CxxList<i64>> {}
    impl VecDeque<u64> {}
    impl LinkedList<VecDeque<i32>> {}
}

pub fn exercise() {
    let sequences = ffi::sequences();

    let stable = ffi::stable(&sequences, false);
    assert_eq!(stable.len(), 3);
    assert!(!stable.is_empty());
    assert!(stable.get(3).is_none());
    assert!(stable.get(usize::MAX).is_none());
    let first = stable.get(0).unwrap();
    assert!(std::ptr::eq(first, stable.get(0).unwrap()));
    assert!(std::ptr::from_ref(first) == ffi::stable_address(&sequences, 0));
    let mut stable_values = Vec::new();
    let mut stable_addresses = Vec::new();
    let mut stable_visits = 0;
    stable.for_each(|value| {
        stable_visits += 1;
        stable_values.push(value.id());
        stable_addresses.push(std::ptr::from_ref(value));
    });
    assert_eq!(stable_visits, 3);
    assert_eq!(stable_values, [41, 42, 43]);
    for (index, address) in stable_addresses.iter().enumerate() {
        let value = stable.get(index).unwrap();
        assert_eq!(value.id(), [41, 42, 43][index]);
        assert!(*address == std::ptr::from_ref(value));
        assert!(*address == ffi::stable_address(&sequences, index));
    }
    assert!(ffi::stable_address(&sequences, 3).is_null());

    let empty_stable = ffi::stable(&sequences, true);
    assert_eq!(empty_stable.len(), 0);
    assert!(empty_stable.is_empty());
    assert!(empty_stable.get(0).is_none());
    let mut empty_stable_visits = 0;
    empty_stable.for_each(|_| empty_stable_visits += 1);
    assert_eq!(empty_stable_visits, 0);

    let nested = ffi::nested(&sequences, false);
    assert_eq!(nested.len(), 4);
    assert!(!nested.is_empty());
    assert!(nested.get(4).is_none());
    assert!(nested.get(usize::MAX).is_none());
    let mut row_addresses = Vec::new();
    let mut row_lengths = Vec::new();
    let mut nested_visits = 0;
    nested.for_each(|row| {
        nested_visits += 1;
        row_addresses.push(std::ptr::from_ref(row));
        row_lengths.push(row.len());
    });
    assert_eq!(nested_visits, 4);
    assert_eq!(row_lengths, [1, 1, 0, 2]);
    for (index, address) in row_addresses.iter().enumerate() {
        let row = nested.get(index).unwrap();
        assert!(*address == std::ptr::from_ref(row));
        assert!(std::ptr::eq(row, nested.get(index).unwrap()));
    }
    assert_eq!(nested.get(0).unwrap().get(0), Some(&518));
    assert_eq!(nested.get(1).unwrap().get(0), Some(&519));
    assert!(nested.get(2).unwrap().get(0).is_none());
    assert_eq!(nested.get(3).unwrap().get(0), Some(&7001));
    assert_eq!(nested.get(3).unwrap().get(1), Some(&7002));
    assert!(nested.get(3).unwrap().get(2).is_none());
    assert!(
        std::ptr::from_ref(nested.get(0).unwrap().get(0).unwrap())
            == ffi::nested_value(&sequences, 0, 0)
    );
    assert!(
        std::ptr::from_ref(nested.get(3).unwrap().get(1).unwrap())
            == ffi::nested_value(&sequences, 3, 1)
    );
    assert!(ffi::nested_value(&sequences, 2, 0).is_null());
    assert!(ffi::nested_value(&sequences, 3, 2).is_null());
    assert!(ffi::nested_value(&sequences, 4, 0).is_null());

    let mut nested_values = Vec::new();
    for outer in 0..nested.len() {
        let row = nested.get(outer).unwrap();
        let mut addresses = Vec::new();
        let mut visits = 0;
        row.for_each(|value| {
            visits += 1;
            nested_values.push(*value);
            addresses.push(std::ptr::from_ref(value));
        });
        assert_eq!(visits, row.len());
        for (inner, address) in addresses.iter().enumerate() {
            assert!(*address == ffi::nested_value(&sequences, outer, inner));
        }
    }
    assert_eq!(nested_values, [518, 519, 7001, 7002]);

    let empty_nested = ffi::nested(&sequences, true);
    assert_eq!(empty_nested.len(), 0);
    assert!(empty_nested.is_empty());
    assert!(empty_nested.get(0).is_none());
    let mut empty_nested_visits = 0;
    empty_nested.for_each(|_| empty_nested_visits += 1);
    assert_eq!(empty_nested_visits, 0);

    let mut deque: VecDeque<u64> = VecDeque::with_capacity(16);
    for value in 18..=33 {
        deque.push_back(value);
    }
    for _ in 0..8 {
        deque.pop_front();
    }
    for value in 34..=36 {
        deque.push_back(value);
    }
    assert_eq!(
        deque.as_slices(),
        (&[26, 27, 28, 29, 30, 31, 32, 33][..], &[34, 35, 36][..])
    );
    assert!(ffi::check_rust_deque(&deque, false));
    let empty_deque = VecDeque::<u64>::new();
    assert!(ffi::check_rust_deque(&empty_deque, true));

    let mut inner: VecDeque<i32> = VecDeque::with_capacity(4);
    for value in 6..=9 {
        inner.push_back(value);
    }
    inner.pop_front();
    inner.push_back(10);
    assert_eq!(inner.as_slices(), (&[7, 8, 9][..], &[10][..]));
    let mut linked: LinkedList<VecDeque<i32>> = LinkedList::new();
    linked.push_back(VecDeque::new());
    linked.push_back(inner);
    assert!(ffi::check_rust_linked(&linked, false));
    let empty_linked = LinkedList::<VecDeque<i32>>::new();
    assert!(ffi::check_rust_linked(&empty_linked, true));
}
