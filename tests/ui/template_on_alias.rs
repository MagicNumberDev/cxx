mod outside {}

#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        #[cxx_template]
        type Alias = crate::outside::Alias;
    }
}

fn main() {}
