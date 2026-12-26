#[cxx::bridge]
mod ffi {
    extern "Rust" {
        #[cxx_template]
        type Handle<T>;
    }
}

fn main() {}
