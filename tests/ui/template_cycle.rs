#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Pair<T, U>;

        type Node;

        #[cxx_instance(Pair<Second, Node>)]
        type First;

        #[cxx_instance(Pair<Node, First>)]
        type Second;
    }
}

fn main() {}
