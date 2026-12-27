#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type H<T>;
        #[cxx_instance(H<H<H<H<H<H<H<H<i32>>>>>>>>)]
        type D8;
        #[cxx_instance(H<H<H<H<H<H<H<D8>>>>>>>)]
        type D15;

        #[cxx_template]
        type Pair<T, U>;
        #[cxx_instance(Pair<i32, i32>)]
        type T1;
        #[cxx_instance(Pair<T1, T1>)]
        type T2;
        #[cxx_instance(Pair<T2, T2>)]
        type T3;
        #[cxx_instance(Pair<T3, T3>)]
        type T4;
        #[cxx_instance(Pair<T4, T4>)]
        type T5;
        #[cxx_instance(Pair<T5, T5>)]
        type T6;
        #[cxx_instance(Pair<T6, T6>)]
        type T7;
        #[cxx_instance(Pair<T7, T7>)]
        type T8;
        #[cxx_instance(Pair<T8, T8>)]
        type T9;
        #[cxx_instance(Pair<T9, T9>)]
        type T10;
        #[cxx_instance(Pair<T10, T10>)]
        type T11;

        // Only the outer codec exceeds the depth or expanded node limit.
        #[cxx_return(via = demo::Outer<demo::Inner<D15>>)]
        fn deep() -> Result<i32>;

        #[cxx_arg(name = x, via = demo::Outer<demo::Inner<T11>>)]
        fn large(x: i32) -> Result<()>;
    }
}

fn main() {}
