//! Both APIs project the very same objects from independent native libraries.
#[cxx::bridge(namespace = "composition")]
#[cxx_alias(PairArrays = CxxList<CxxPair<i32, CxxArray<u16, 3>>>)]
#[cxx_alias(OwnedPairs = UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
#[cxx_alias(SharedPairs = SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
mod ffi {
    unsafe extern "C++" {
        include!("composition.hpp");
        #[cxx_name = "Item"]
        type Element = composition_owner::ffi::Item;
        type Store = composition_owner::ffi::Store;
        #[cxx_template]
        type Entry<T>;
        #[cxx_instance(Entry<Element>)]
        type Record = composition_owner::ffi::Row;
        fn original(self: CxxRef<Record>, other: CxxRef<Element>) -> CxxRef<Element>;
        #[rust_name = "read_item"]
        fn read(self: CxxRef<Element>) -> i32;
        fn reset(self: CxxMut<Element>);
        #[cxx_name = "weights"]
        fn imported_weights(s: &Store) -> &CxxMap<i32, i32>;
        fn again(s: &Store) -> &CxxVector<CxxOptional<Record>>;
        fn more(s: &Store) -> &CxxVector<CxxOptional<i32>>;
        #[cxx_name = "pointers"]
        fn handles(s: &Store) -> &CxxVector<SharedPtr<i32>>;
        #[cxx_name = "pair_array_list"]
        fn imported_pair_array_list(s: &Store) -> &CxxList<CxxPair<i32, CxxArray<u16, 3>>>;
        #[cxx_name = "item_of"]
        fn element_of(row: &Record) -> &Element;
        fn value(row: &Record) -> i32;
        #[cxx_arg(name = "row", via = composition::HandleCodec<Record>)]
        #[cxx_return(via = composition::HandleCodec<Element>)]
        fn share_item(row: SharedPtr<Record>) -> Result<SharedPtr<Element>>;
        fn share_pairs(
            p: UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>,
        ) -> Result<SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>>;
    }
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxMap<i32, i32> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxVector<CxxOptional<i32>> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxVector<SharedPtr<i32>> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>> {}
}

// Both directions type-check without spelling either bridge's private tags.
fn share(handle: composition_owner::ffi::OwnedPairs) -> composition_owner::ffi::SharedPairs {
    let call: fn(ffi::OwnedPairs) -> Result<ffi::SharedPairs, cxx::Exception> = ffi::share_pairs;
    call(handle).unwrap()
}

fn exercise_owned_pairs() {
    use composition_owner::ffi as owner;
    let drops = owner::pair_drops();
    let unique = owner::make_pairs().unwrap();
    assert!(!unique.is_null());
    assert_eq!(unique.len(), 2);
    let address = unique.as_ptr();
    let pair = unique.get(1).unwrap();
    let pair_address = std::ptr::from_ref(pair);
    let cell = std::ptr::from_ref(pair.second().get(2).unwrap());
    assert_eq!(*pair.first(), -19);

    let shared = share(unique);
    assert_eq!(owner::pair_owners(&shared), 1);
    assert_eq!(shared.as_ptr(), address);
    let copy: ffi::SharedPairs = shared.clone();
    assert_eq!(owner::pair_owners(&copy), 2);
    drop(shared);
    assert_eq!(owner::pair_drops(), drops);
    assert_eq!(owner::pair_owners(&copy), 1);
    assert_eq!(copy.as_ptr(), address);
    let pair = copy.get(1).unwrap();
    assert_eq!(std::ptr::from_ref(pair), pair_address);
    assert_eq!(std::ptr::from_ref(pair.second().get(2).unwrap()), cell);
    assert_eq!(pair.second().get(2), Some(&55));
    assert_eq!(*copy.get(0).unwrap().first(), 71);
    drop(copy);
    assert_eq!(owner::pair_drops(), drops + 1);
}

fn read_pairs(store: &ffi::Store) -> &composition_owner::ffi::PairArrays {
    let read: fn(&ffi::Store) -> &ffi::PairArrays = ffi::imported_pair_array_list;
    read(store)
}

pub fn exercise() {
    use composition_owner::ffi as owner;
    let s = owner::store();
    let mut other = owner::store();
    let row_ref = owner::row_ref(&s);
    let original = {
        let changed = owner::writable(other.pin_mut());
        let alias = changed;
        assert_eq!(ffi::read_item(changed.into()), 17);
        ffi::reset(alias);
        assert_eq!(ffi::read_item(changed.into()), 0);
        ffi::original(row_ref, changed.into())
    };
    drop(other);
    assert_eq!(ffi::read_item(original), 17);
    // SAFETY: the standard integer comparator has no side effects.
    let weights = ffi::imported_weights(&s);
    assert!(std::ptr::eq(weights, owner::weights(&s)));
    assert_eq!(unsafe { weights.try_get(&7) }.unwrap(), Some(&91));
    let rows = ffi::again(&s);
    assert!(std::ptr::eq(rows, owner::entries(&s)));
    assert!(rows.get(0).unwrap().is_none());
    let row = rows.get(1).unwrap().as_ref().unwrap();
    assert_eq!(ffi::value(row), 17);
    assert_eq!(original.as_ptr(), std::ptr::from_ref(owner::item_of(row)));
    assert!(std::ptr::eq(ffi::element_of(row), owner::item_of(row)));
    let nums = ffi::more(&s);
    assert!(std::ptr::eq(nums, owner::numbers(&s)));
    assert_eq!(nums.get(1).unwrap().as_ref(), Some(&42));
    let handles = ffi::handles(&s);
    assert!(std::ptr::eq(handles, owner::pointers(&s)));
    assert!(handles.get(0).unwrap().is_null());
    assert_eq!(handles.get(1).unwrap().as_ref(), Some(&31));

    let owner_pairs = owner::pair_array_list(&s);
    exercise_owned_pairs();
    let pairs = read_pairs(&s);
    assert!(std::ptr::eq(pairs, owner_pairs));

    let mut owner_rows = Vec::new();
    owner_pairs.for_each(|pair| {
        let array = pair.second();
        let mut cells = Vec::new();
        for index in 0..array.len() {
            cells.push(*array.get(index).unwrap());
        }
        owner_rows.push((*pair.first(), cells));
    });
    let mut imported_rows = Vec::new();
    pairs.for_each(|pair| {
        let array = pair.second();
        let mut cells = Vec::new();
        for index in 0..array.len() {
            cells.push(*array.get(index).unwrap());
        }
        imported_rows.push((*pair.first(), cells));
    });
    assert_eq!(imported_rows, owner_rows);
    assert_eq!(
        imported_rows,
        vec![(29, vec![4, 19, 60000]), (-37, vec![0, 65535, 513])]
    );

    let pair = pairs.get(1).unwrap();
    let owner_pair = owner_pairs.get(1).unwrap();
    assert!(std::ptr::eq(pair, owner_pair));
    assert_eq!(*pair.first(), *owner_pair.first());
    let array = pair.second();
    let owner_array = owner_pair.second();
    assert!(std::ptr::eq(array, owner_array));
    assert_eq!(array.len(), 3);
    for index in 0..array.len() {
        assert_eq!(array.get(index), owner_array.get(index));
        assert!(std::ptr::eq(
            array.get(index).unwrap(),
            owner_array.get(index).unwrap()
        ));
    }
    assert_eq!(array.get(2), Some(&513));
    assert!(array.get(3).is_none());
    assert!(pairs.get(2).is_none());

    // Record and Element are the owner's Entry<Item> and Item. Only the item
    // handle keeps the original row alive after the consuming call.
    let row_address = std::ptr::from_ref(row);
    let item_address = original.as_ptr();
    let row: cxx::SharedPtr<ffi::Record> = owner::share_row(s).unwrap();
    assert_eq!(row.as_ptr(), row_address);
    let weak = row.downgrade();
    let item: cxx::SharedPtr<owner::Item> = ffi::share_item(row).unwrap();
    assert_eq!(item.as_ptr(), item_address);
    let live_row = weak.upgrade();
    assert_eq!(live_row.as_ptr(), row_address);
    assert_eq!(ffi::value(&live_row), 17);
    drop(live_row);
    drop(item);
    assert!(weak.upgrade().is_null());

    let empty = owner::share_row(cxx::UniquePtr::null()).unwrap();
    assert!(empty.is_null());
    assert!(ffi::share_item(empty).unwrap().is_null());
}
