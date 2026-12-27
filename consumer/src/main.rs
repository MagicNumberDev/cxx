//! Runs the same scenario through the handwritten bridge and through the
//! extension, and checks that they behave alike.

mod manual;
mod templates;

// The bound is what lets a `UniquePtr<Handle>` to an opaque type be dereferenced,
// pinned and released.
fn exercise<Handle: cxx::memory::UniquePtrTarget>(
    handle_id: fn(&Handle) -> usize,
    handle_reset: fn(std::pin::Pin<&mut Handle>, usize),
    make_handle: fn(usize) -> cxx::UniquePtr<Handle>,
    release_handle: fn(cxx::UniquePtr<Handle>) -> usize,
) {
    let mut handle = make_handle(1);
    assert_eq!(1, handle_id(&handle));
    handle_reset(handle.pin_mut(), 2);
    assert_eq!(2, handle_id(&handle));
    // Ownership moves into C++.
    assert_eq!(2, release_handle(handle));
}

fn main() {
    exercise(
        manual::ffi::handle_id,
        manual::ffi::handle_reset,
        manual::ffi::make_handle,
        manual::ffi::release_handle,
    );
    exercise(
        templates::ffi::instance_handle_id,
        templates::ffi::instance_handle_reset,
        templates::ffi::make_instance_handle,
        templates::ffi::release_instance_handle,
    );
    let node = templates::ffi::make_native_handle(5).unwrap();
    assert_eq!(5, node.id());
    let node = templates::ffi::make_native_handle(7).unwrap();
    templates::ffi::save_native_handle(node).unwrap();
    assert_eq!(7, templates::ffi::saved_native_id());

    // The same owning callback through the extension path: Box<Closure> is
    // lifted by ClosureFn into std::function<int32_t(int32_t)>.
    let offset = 7;
    let closure = templates::Closure::new(move |n| n + offset);
    templates::ffi::install_closure(Box::new(closure)).unwrap();
    assert_eq!(12, templates::ffi::invoke_closure(5));
    templates::ffi::clear_closure();

    // A C++-created owning function called explicitly from Rust.
    let add5 = templates::ffi::make_cxx_function(5);
    assert_eq!(12, templates::ffi::call_cxx_function(&add5, 7));

    // The handwritten owning callback, the reference for a future extension.
    // `manual::Transform` is the Rust struct; the bridge refers to it.
    let offset = 7;
    let transform = manual::Transform::new(move |n| n + offset);
    manual::ffi::install(Box::new(transform));
    assert_eq!(12, manual::ffi::invoke_saved(5));
    manual::ffi::clear();

    println!("ok");
}
