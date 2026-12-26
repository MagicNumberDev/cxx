#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Missing>)]
        type HandleOfMissing;
    }
}

fn main() {}
