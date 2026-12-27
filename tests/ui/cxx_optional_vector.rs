#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Node;
        fn inspect(batch: &CxxVector<CxxOptional<Node>>);
    }
}

fn main() {}
