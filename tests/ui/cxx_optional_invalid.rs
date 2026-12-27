#[cxx::bridge]
mod ffi {
    extern "Rust" {
        type Local;
    }
    unsafe extern "C++" {
        fn by_value(opt: CxxOptional<i32>);
        fn unpinned(opt: &mut CxxOptional<i32>);
        fn rust_element(opt: &CxxOptional<Local>);
        fn unsupported(opt: &CxxOptional<bool>);
        fn nested(opt: &CxxOptional<CxxVector<i32>>);
    }
}

fn main() {}
