#[cxx::bridge]
mod ffi {
    struct View<'v> {
        text: &'v str,
    }

    unsafe extern "C++" {
        type A;
        fn view<'a>(source: CxxRef<'a, A>) -> View<'a>;
    }
}

fn main() {}
