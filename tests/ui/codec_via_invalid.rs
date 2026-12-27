#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Pair<T, U>;

        #[cxx_return(via = demo::Outer<demo::Inner<CxxVector<Missing>>>)]
        fn unknown() -> Result<i32>;

        #[cxx_arg(name = x, via = demo::Encode<Pair<i32>>)]
        fn arity(x: i32) -> Result<()>;

        #[cxx_return(via = rust::codec::Identity<CxxStringView>)]
        fn erased() -> Result<i32>;
    }
}

fn main() {}
