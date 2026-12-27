#[cxx::bridge]
mod ffi {
    struct View<'v> {
        text: &'v str,
    }

    struct Outer<'o> {
        views: [View<'o>; 2],
    }

    unsafe extern "C++" {
        type A;
        fn views<'a>(source: CxxRef<'a, A>) -> Result<Outer<'a>>;
    }
}

fn main() {}
