#[cxx::bridge]
mod native {
    extern "C++" {
        type Item;
    }
}

unsafe impl Send for native::Item {}
unsafe impl Sync for native::Item {}

#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Item = crate::native::Item;
        fn downgrade(value: Option<Arc<Item>>) -> Weak<Item>;
    }
}

fn main() {}
