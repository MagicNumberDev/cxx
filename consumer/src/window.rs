//! A downstream container participates on both sides without a compiler hook.
#[cxx::bridge(namespace = "extension_test")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/window.hpp");
        type Cell;
        #[cxx_template]
        type Window<T>;
        #[cxx_instance(Window<CxxVector<CxxOptional<Cell>>>)]
        type Page;
        #[cxx_instance(Window<Page>)]
        type Book;
        fn shelf() -> UniquePtr<CxxVector<CxxOptional<Book>>>;
        #[cxx_name = "selected"]
        fn page(book: &Book) -> &Page;
        #[cxx_name = "selected"]
        fn column(page: &Page) -> &CxxVector<CxxOptional<Cell>>;
        fn original(s: &CxxVector<CxxOptional<Book>>) -> *const Cell;
        fn read_cell(c: &Cell) -> i32;
    }
}

pub fn exercise() {
    let shelf = ffi::shelf();
    assert!(shelf.get(0).unwrap().is_none());
    let book = shelf.get(1).unwrap().as_ref().unwrap();
    let column = ffi::column(ffi::page(book));
    assert_eq!(column.len(), 3);
    let cell = column.get(2).unwrap().as_ref().unwrap();
    assert_eq!(ffi::read_cell(cell), 77);
    assert_eq!(std::ptr::from_ref(cell), ffi::original(&shelf));
}
