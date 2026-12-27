#[cxx::bridge]
mod ffi {
    struct Before { x: u32 }
    enum KindBefore { A }

    unsafe extern "C++" {
        type Node;
        #[cxx_template]
        type Handle<T>;
        #[cxx_instance(Handle<Node>)]
        type Before;
        #[cxx_instance(Handle<Before>)]
        type After;
        #[cxx_instance(Handle<After>)]
        type KindBefore;
        #[cxx_instance(Handle<KindBefore>)]
        type KindAfter;
    }

    struct After { x: u32 }
    enum KindAfter { A }
}

fn main() {}
