#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_return(via = "demo::NodeCodec")]
        fn borrowed() -> Result<&'static Node>;
    }
}

fn main() {}
