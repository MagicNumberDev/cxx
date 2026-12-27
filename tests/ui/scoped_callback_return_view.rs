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
        fn visit(cb: fn(CxxRef<A>) -> Outer<'static>);
    }
}

fn main() {}
