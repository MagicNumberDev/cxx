#[cxx::bridge]
mod ffi {
    struct View<'v> {
        text: &'v str,
    }

    unsafe extern "C++" {
        type A;

        #[cxx_arg(name = "owner", via = "demo::OwnerCodec::CxxScoped", scoped)]
        fn text<'a>(other: &'a A, owner: UniquePtr<A>) -> Result<&'a str>;

        #[cxx_arg(name = "owner", via = "demo::OwnerCodec::CxxScoped", scoped)]
        unsafe fn view<'a>(owner: UniquePtr<A>, other: &'a A) -> Result<View<'a>>;
    }
}

fn main() {}
