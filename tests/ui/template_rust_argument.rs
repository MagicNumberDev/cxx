#[cxx::bridge(namespace = "demo")]
mod ffi {
    extern "Rust" {
        type R;
    }

    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<R>)]
        type HandleOfR;
    }
}

fn main() {}
