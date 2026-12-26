#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        type Node;

        #[cxx_template]
        type NoParams;

        #[cxx_template]
        type WithLifetime<'a, T>;

        #[cxx_template]
        type WithDefault<T = Node>;

        #[cxx_template]
        type WithConst<const N: usize>;

        #[cxx_template]
        type Duplicate<T, T>;

        #[cxx_template]
        #[cxx_instance(NoParams<Node>)]
        type Both;
    }
}

fn main() {}
