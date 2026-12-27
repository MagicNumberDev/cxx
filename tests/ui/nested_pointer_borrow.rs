#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Shelf;
        type Node;
        fn make() -> UniquePtr<Shelf>;
        fn items(s: &Shelf) -> &CxxVector<UniquePtr<Node>>;
    }
}

fn escape() -> &'static ffi::Node {
    let shelf = ffi::make();
    ffi::items(&shelf).get(0).unwrap().as_ref().unwrap()
}

fn exclusive(shelf: &ffi::Shelf) -> &mut ffi::Node {
    ffi::items(shelf).get(0).unwrap().as_ref().unwrap()
}

fn main() {}
