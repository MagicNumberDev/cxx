#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        type Store;
        fn read(self: &Store) -> &CxxOptional<Node>;
        fn reset(self: Pin<&mut Store>);
    }
}

fn escape(store: &ffi::Store) -> Option<&'static ffi::Node> {
    store.read().as_ref()
}

fn reset(mut store: std::pin::Pin<&mut ffi::Store>) {
    let node = store.read().as_ref();
    store.as_mut().reset();
    drop(node);
}

fn main() {}
