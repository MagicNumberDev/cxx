#[cxx::bridge(namespace = "composition")]
#[cxx_alias(PairArrays = CxxList<CxxPair<i32, CxxArray<u16, 3>>>)]
#[cxx_alias(OwnedPairs = UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
#[cxx_alias(SharedPairs = SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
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
        fn make_pairs() -> Result<UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>>;
        fn pair_drops() -> usize;
        fn pair_owners(p: &SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>) -> usize;
        /// # Errors
        ///
        /// For a non-null store, returns an error if allocation of the shared
        /// control block fails, if index 1 is out of bounds for `rows`, or if
        /// `rows[1]` is empty.
        #[cxx_return(via = composition::HandleCodec<Row>)]
        fn share_row(s: UniquePtr<Store>) -> Result<SharedPtr<Row>>;
        fn row_ref(s: &Store) -> CxxRef<Row>;
        fn writable(s: Pin<&mut Store>) -> CxxMut<Item>;
        fn weights(s: &Store) -> &CxxMap<i32, i32>;
        fn entries(s: &Store) -> &CxxVector<CxxOptional<Row>>;
        fn item_of(row: &Row) -> &Item;
        fn numbers(s: &Store) -> &CxxVector<CxxOptional<i32>>;
        fn pointers(s: &Store) -> &CxxVector<SharedPtr<i32>>;
        fn pair_array_list(s: &Store) -> &CxxList<CxxPair<i32, CxxArray<u16, 3>>>;
    }
    // The importer uses these operations through the Row and Item aliases.
    impl WeakPtr<Row> {}
    impl SharedPtr<Item> {}
    impl CxxMap<i32, i32> {}
    // The importer may share the list, so this bridge owns both handle ABIs.
    impl SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>> {}
}
