#[cxx::bridge(namespace = "nesting")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/composition.hpp");
        type Data;
        type Anchor;
        fn id(self: &Anchor) -> i32;
        #[cxx_template]
        type Wrapper<T>;
        #[cxx_instance(Wrapper<CxxOptional<i32>>)]
        type Entry;
        fn create() -> UniquePtr<Data>;
        #[cxx_name = "deep"]
        fn deep_ref(d: &Data) -> CxxRef<CxxOptional<CxxVector<CxxOptional<Anchor>>>>;
        fn list_mut(d: Pin<&mut Data>) -> CxxMut<CxxVector<CxxOptional<Anchor>>>;
        fn list_len(list: CxxRef<CxxVector<CxxOptional<Anchor>>>) -> usize;
        fn pointer_ref(d: &Data) -> CxxRef<SharedPtr<Anchor>>;
        fn points_to(v: CxxRef<SharedPtr<Anchor>>) -> bool;
        fn text_mut(d: Pin<&mut Data>) -> CxxMut<CxxString>;
        fn text_len(s: CxxRef<CxxString>) -> usize;
        fn entry_ref(d: &Data) -> CxxRef<Entry>;
        fn entry_value(e: CxxRef<Entry>) -> i32;
        fn matrix(d: &Data) -> &CxxVector<CxxVector<i32>>;
        fn nested(d: &Data, full: bool) -> &CxxOptional<CxxOptional<i32>>;
        fn deep(d: &Data) -> &CxxOptional<CxxVector<CxxOptional<Anchor>>>;
        fn address(d: &Data) -> *const Anchor;
        fn same(d: &Data, v: &CxxOptional<CxxVector<CxxOptional<Anchor>>>) -> bool;
        fn owners(d: &Data) -> &CxxVector<UniquePtr<Anchor>>;
        fn single(d: &Data) -> &CxxOptional<UniquePtr<Anchor>>;
        fn shares(d: &Data) -> &CxxVector<SharedPtr<Anchor>>;
        fn watchers(d: &Data) -> &CxxVector<WeakPtr<Anchor>>;
        fn shared(d: &Data) -> &CxxOptional<SharedPtr<Anchor>>;
        fn states(d: &Data) -> &CxxVector<CxxOptional<SharedPtr<Anchor>>>;
        fn count(d: &Data) -> usize;
        fn entries(d: &Data) -> &CxxVector<Entry>;
        fn item(e: &Entry) -> &CxxOptional<i32>;
        fn owned() -> UniquePtr<CxxOptional<CxxVector<CxxOptional<Anchor>>>>;
        fn share_list() -> SharedPtr<CxxVector<CxxOptional<Anchor>>>;
        fn weak_list(
            v: &SharedPtr<CxxVector<CxxOptional<Anchor>>>,
        ) -> WeakPtr<CxxVector<CxxOptional<Anchor>>>;
        fn share_numbers() -> SharedPtr<CxxVector<i32>>;
        fn weak_numbers(v: &SharedPtr<CxxVector<i32>>) -> WeakPtr<CxxVector<i32>>;
        fn integers() -> UniquePtr<CxxOptional<CxxVector<i32>>>;
        fn share_entry() -> SharedPtr<Entry>;
    }
}

pub fn exercise() {
    let mut data = ffi::create();
    assert_eq!(
        ffi::deep_ref(&data).as_ptr(),
        std::ptr::from_ref(ffi::deep(&data))
    );
    let list = ffi::list_mut(data.pin_mut());
    let alias = list;
    assert_eq!(ffi::list_len(list.into()), 2);
    assert_eq!(list.as_ptr(), alias.as_ptr());
    let count = ffi::count(&data);
    assert!(ffi::points_to(ffi::pointer_ref(&data)));
    assert_eq!(ffi::count(&data), count);
    assert_eq!(ffi::text_len(ffi::text_mut(data.pin_mut()).into()), 3);
    assert_eq!(ffi::entry_value(ffi::entry_ref(&data)), 15);
    let rows = ffi::matrix(&data);
    assert_eq!(
        rows.iter().map(|row| row.len()).collect::<Vec<_>>(),
        [2, 0, 1]
    );
    assert_eq!(rows.get(0).unwrap().as_slice(), [1, 2]);
    assert!(ffi::nested(&data, false).as_ref().unwrap().is_none());
    assert_eq!(
        ffi::nested(&data, true).as_ref().unwrap().as_ref(),
        Some(&12)
    );
    let deep = ffi::deep(&data);
    assert!(ffi::same(&data, deep));
    let node = deep.as_ref().unwrap().get(1).unwrap().as_ref().unwrap();
    assert_eq!(node.id(), 6);
    assert_eq!(std::ptr::from_ref(node), ffi::address(&data));
    assert!(ffi::owners(&data).get(0).unwrap().is_null());
    assert_eq!(ffi::owners(&data).get(1).unwrap().id(), 7);
    assert_eq!(ffi::single(&data).as_ref().unwrap().id(), 8);
    let before = ffi::count(&data);
    let shared = ffi::shared(&data).as_ref().unwrap();
    let states = ffi::states(&data);
    assert!(states.get(0).unwrap().is_none());
    assert!(states.get(1).unwrap().as_ref().unwrap().is_null());
    assert_eq!(
        states.get(2).unwrap().as_ref().unwrap().as_ptr(),
        shared.as_ptr()
    );
    assert_eq!(ffi::shares(&data).get(0).unwrap().as_ptr(), shared.as_ptr());
    assert!(ffi::watchers(&data).get(0).unwrap().expired());
    assert!(!ffi::watchers(&data).get(1).unwrap().expired());
    assert_eq!(shared.id(), 9);
    assert_eq!(ffi::count(&data), before);
    let entries = ffi::entries(&data);
    assert_eq!(ffi::item(entries.get(0).unwrap()).as_ref(), Some(&15));
    assert!(ffi::item(entries.get(1).unwrap()).is_none());
    assert_eq!(ffi::item(&ffi::share_entry()).as_ref(), Some(&19));
    let owner = ffi::owned();
    let list = owner.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(list.get(1).unwrap().as_ref().unwrap().id(), 11);
    let shared = ffi::share_list();
    let weak = ffi::weak_list(&shared);
    let second = weak.upgrade();
    drop(shared);
    assert_eq!(second.get(0).unwrap().as_ref().unwrap().id(), 16);
    drop(second);
    assert!(weak.upgrade().is_null());
    let numbers = ffi::share_numbers();
    let native_weak = ffi::weak_numbers(&numbers);
    let rust_weak = numbers.downgrade();
    let upgraded = rust_weak.upgrade();
    assert_eq!(upgraded.as_ptr(), numbers.as_ptr());
    drop(numbers);
    assert_eq!(native_weak.upgrade().as_slice(), [23, 23]);
    drop(upgraded);
    assert!(native_weak.upgrade().is_null());
    assert!(rust_weak.upgrade().is_null());
    let ints = ffi::integers();
    assert_eq!(
        ints.as_ref().unwrap().as_ref().unwrap().as_slice(),
        [4, 4, 4]
    );
}
