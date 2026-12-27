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
        fn again(s: &Store) -> &CxxVector<CxxOptional<Record>>;
        fn more(s: &Store) -> &CxxVector<CxxOptional<i32>>;
        #[cxx_name = "pointers"]
        fn handles(s: &Store) -> &CxxVector<SharedPtr<i32>>;
        #[cxx_name = "item_of"]
        fn element_of(row: &Record) -> &Element;
        fn value(row: &Record) -> i32;
    }
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxVector<CxxOptional<i32>> {}
    #[cxx_reuse(composition_owner::ffi)]
    impl CxxVector<SharedPtr<i32>> {}
}

pub fn exercise() {
    use composition_owner::ffi as owner;
    let s = owner::store();
    let rows = ffi::again(&s);
    assert!(std::ptr::eq(rows, owner::entries(&s)));
    assert!(rows.get(0).unwrap().is_none());
    let row = rows.get(1).unwrap().as_ref().unwrap();
    assert_eq!(ffi::value(row), 17);
    assert!(std::ptr::eq(ffi::element_of(row), owner::item_of(row)));
    let nums = ffi::more(&s);
    assert!(std::ptr::eq(nums, owner::numbers(&s)));
    assert_eq!(nums.get(1).unwrap().as_ref(), Some(&42));
    let handles = ffi::handles(&s);
    assert!(std::ptr::eq(handles, owner::pointers(&s)));
    assert!(handles.get(0).unwrap().is_null());
    assert_eq!(handles.get(1).unwrap().as_ref(), Some(&31));
}
