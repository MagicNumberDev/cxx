#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type A;
        type B;
        fn project(self: CxxRef<A>) -> CxxMut<B>;
    }
}

fn main() {}
