//! Both APIs project the very same objects from independent native libraries.
#[cxx::bridge(namespace = "composition")]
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
        #[cxx_name = "item_of"]
        fn element_of(row: &Record) -> &Element;
        fn value(row: &Record) -> i32;
    }
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxMap<i32, i32> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxVector<CxxOptional<i32>> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxVector<SharedPtr<i32>> {}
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
}
