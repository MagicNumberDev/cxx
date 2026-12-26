#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Pair<T, U>;

        type Node;

        #[cxx_instance(Pair<Node>)]
        type Bad;
    }
}

fn main() {}
