#[cxx::bridge]
mod ffi {
    struct View<'a> {
        text: &'a str,
    }

    struct Batch<'a> {
        views: [View<'a>; 2],
    }

    unsafe extern "C++" {
        type Key;

        #[cxx_arg(name = value, via = demo::MyScopedCodec<Key>, scoped)]
        unsafe fn leak<'a>(value: String, other: &'a Key) -> Result<Batch<'a>>;

        #[cxx_arg(name = value, via = demo::MyScopedCodec<Key>, scoped)]
        #[cxx_return(via = demo::Lower<Key>)]
        fn lower<'a>(other: &'a Key, value: String) -> Result<Vec<View<'a>>>;
    }
}

fn main() {}
