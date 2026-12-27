#[cxx::bridge(namespace = "composition")]
pub mod ffi {
    unsafe extern "C++" {
        include!("composition.hpp");
        type Item;
        type Store;
        #[cxx_template]
        type Entry<T>;
        #[cxx_instance(Entry<Item>)]
        type Row;
        fn store() -> UniquePtr<Store>;
        fn row_ref(s: &Store) -> CxxRef<Row>;
        fn writable(s: Pin<&mut Store>) -> CxxMut<Item>;
        fn weights(s: &Store) -> &CxxMap<i32, i32>;
        fn entries(s: &Store) -> &CxxVector<CxxOptional<Row>>;
        fn item_of(row: &Row) -> &Item;
        fn numbers(s: &Store) -> &CxxVector<CxxOptional<i32>>;
        fn pointers(s: &Store) -> &CxxVector<SharedPtr<i32>>;
        fn pair_array_list(
            s: &Store,
        ) -> &CxxList<CxxPair<i32, CxxArray<u16, 3>>>;
    }
    impl CxxMap<i32, i32> {}
}
