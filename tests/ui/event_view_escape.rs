#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        type Event;
        fn first(self: &Event) -> &[u8];
    }
}

fn register(_: impl for<'a> Fn(&'a ffi::Event) + 'static) {}
fn retain(_: &'static [u8]) {}

fn main() {
    register(|event| retain(event.first()));
}
