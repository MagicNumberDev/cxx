#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        #[cxx_return(via = "demo::Codec; using Extra = int;")]
        fn quoted() -> Result<i32>;

        #[cxx_arg(name = x, via = demo::Codec<"int; using Extra = int;">)]
        fn literal(x: i32) -> Result<()>;
    }
}

fn main() {}
