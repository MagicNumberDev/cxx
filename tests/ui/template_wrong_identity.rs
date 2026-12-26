#[cxx::bridge(namespace = "demo")]
mod here {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        type Node;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;
    }
}

#[cxx::bridge(namespace = "demo")]
mod there {
    unsafe extern "C++" {
        type Node = crate::here::Node;

        type Other;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Other>)]
        type NodeHandle = crate::here::NodeHandle;
    }
}

fn main() {}
