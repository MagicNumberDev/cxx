#[cxx::bridge(namespace = "collections")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/collections.hpp");
        #[namespace = "composition"]
        #[cxx_name = "Item"]
        type Key = composition_owner::ffi::Item;
        type Value;
        type Tables;
        type Explode;
        fn sorted(t: &Tables) -> &CxxSet<i32>;
        fn unique(t: &Tables) -> &CxxUnorderedSet<i32>;
        fn record(
            t: &Tables,
        ) -> &CxxTuple<i32, CxxPair<i32, CxxString>, CxxArray<CxxOptional<Value>, 2>>;
        fn empty(t: &Tables) -> &CxxArray<i32, 0>;
        fn choice(t: &Tables, fail: bool) -> &CxxVariant<i32, i32, Explode>;
        fn check_sets(
            a: &BTreeSet<i32>,
            b: &HashSet<i32>,
            t: &(i32, String, BTreeSet<i32>),
        ) -> bool;
        fn check_rust_maps(a: &BTreeMap<i32, String>, b: &HashMap<i32, i32>) -> bool;
        fn tables() -> Result<UniquePtr<Tables>>;
        fn number(self: &Value) -> i32;
        fn ordered(t: &Tables) -> &CxxMap<Key, CxxOptional<Value>>;
        fn bad_key(t: &Tables) -> &Key;
        fn hashed(t: &Tables) -> &CxxVector<CxxUnorderedMap<i32, CxxString>>;
        fn identity(t: &CxxUnorderedMap<i32, CxxString>)
        -> CxxRef<CxxUnorderedMap<i32, CxxString>>;
        fn owned() -> Result<UniquePtr<CxxUnorderedMap<i32, CxxString>>>;
    }
    impl BTreeSet<i32> {}
    impl HashSet<i32> {}
    impl CxxUnorderedSet<i32> {}
    impl BTreeMap<i32, String> {}
    impl HashMap<i32, i32> {}
    impl CxxMap<Key, CxxOptional<Value>> {}
    impl CxxUnorderedMap<i32, CxxString> {}
}

pub fn exercise() {
    let a = std::collections::BTreeMap::from([(7, "abc".to_owned()), (2, String::new())]);
    let b = std::collections::HashMap::from([(7, 90), (4, 13)]);
    assert!(ffi::check_rust_maps(&a, &b));
    // SAFETY: native comparators and hashing only read the keys, including
    // the throwing comparison. They neither mutate nor reenter the maps.
    let t = ffi::tables().unwrap();
    let tree = std::collections::BTreeSet::from([9, 3]);
    let hash = std::collections::HashSet::from([4]);
    assert!(ffi::check_sets(
        &tree,
        &hash,
        &(9, "abc".into(), tree.clone())
    ));
    let sorted = ffi::sorted(&t);
    let mut keys = Vec::new();
    sorted.for_each(|k| keys.push(*k));
    assert_eq!(keys, [1, 4]);
    assert_eq!(sorted.get(1), Some(&4));
    assert_eq!(unsafe { ffi::unique(&t).try_get(&6) }.unwrap(), Some(&6));
    let record = ffi::record(&t);
    assert_eq!(*record.get::<0, _>(), 8);
    let pair = record.get::<1, _>();
    assert_eq!(*pair.first(), 7);
    assert_eq!(pair.second().as_bytes(), b"abc");
    let array = record.get::<2, _>();
    assert_eq!(array.len(), 2);
    assert!(array.get(0).unwrap().is_none());
    assert_eq!(array.get(1).unwrap().as_ref().unwrap().number(), 81);
    assert!(array.get(2).is_none());
    assert!(ffi::empty(&t).get(0).is_none());
    let variant = ffi::choice(&t, false);
    assert_eq!(variant.index(), Some(1));
    assert_eq!(variant.get::<0, _>(), None);
    assert_eq!(variant.get::<1, _>(), Some(&13));
    assert_eq!(ffi::choice(&t, true).index(), None);
    assert!(ffi::choice(&t, true).get::<2, _>().is_none());
    let ordered = ffi::ordered(&t);
    assert_eq!(ordered.len(), 2);
    let (key, missing) = ordered.entry(0).unwrap();
    assert!(missing.is_none());
    assert!(unsafe { ordered.try_get(key) }.unwrap().unwrap().is_none());
    let (key, value) = ordered.entry(1).unwrap();
    assert!(std::ptr::eq(
        unsafe { ordered.try_get(key) }.unwrap().unwrap(),
        value
    ));
    assert_eq!(value.as_ref().unwrap().number(), 40);
    assert!(ordered.entry(2).is_none());
    let mut entries = Vec::new();
    ordered.for_each(|k, v| entries.push((k, v)));
    assert_eq!(entries.len(), 2);
    assert!(entries[0].1.is_none());
    assert!(std::ptr::eq(entries[1].0, key));
    assert!(std::ptr::eq(entries[1].1, value));
    assert_eq!(
        unsafe { ordered.try_get(ffi::bad_key(&t)) }
            .err()
            .unwrap()
            .what(),
        "key rejected"
    );
    assert_eq!(value.as_ref().unwrap().number(), 40);
    let map = ffi::hashed(&t).get(0).unwrap();
    assert_eq!(map.len(), 1);
    assert_eq!(ffi::identity(map).as_ptr(), std::ptr::from_ref(map));
    assert_eq!(
        unsafe { map.try_get(&5) }.unwrap().unwrap().as_bytes(),
        b"five"
    );
    assert!(unsafe { map.try_get(&4) }.unwrap().is_none());
    assert!(ffi::owned().unwrap().is_empty());
}
