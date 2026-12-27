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
    let offset = std::sync::Arc::new(7);
    let weak = std::sync::Arc::downgrade(&offset);
    let closure = templates::Closure::new(move |n| {
        templates::ffi::clear_closure();
        n + *offset
    });
    templates::ffi::install_closure(Box::new(closure)).unwrap();
    assert_eq!(12, templates::ffi::invoke_closure(5).unwrap());
    assert!(weak.upgrade().is_none());
    assert_eq!(-1, templates::ffi::invoke_closure(5).unwrap());

    // A C++-created owning function called explicitly from Rust.
    let add5 = templates::ffi::make_cxx_function(5);
    assert_eq!(12, templates::ffi::call_cxx_function(&add5, 7));

    // std::optional<int32_t> through the shared-struct carrier: absent, zero,
    // negative and extreme values keep their presence flag and value.
    let absent = templates::ffi::roundtrip_opt_int(templates::ffi::OptInt {
        present: false,
        value: 0,
    })
    .unwrap();
    assert!(!absent.present);
    assert_eq!(0, absent.value);
    for value in [0, -1, i32::MIN, i32::MAX] {
        let some = templates::ffi::roundtrip_opt_int(templates::ffi::OptInt {
            present: true,
            value,
        })
        .unwrap();
        assert!(some.present);
        assert_eq!(value, some.value);
    }

    // std::optional<MoveOnly> through UniquePtr: null means absence, and a
    // present value is moved, not copied.
    let none = templates::ffi::roundtrip_opt_move(cxx::UniquePtr::null()).unwrap();
    assert!(none.is_null());
    let some = templates::ffi::roundtrip_opt_move(templates::ffi::make_move_only(5)).unwrap();
    assert_eq!(5, some.value());

    // A failing lift leaves the target uncalled and reports the error.
    let err = templates::ffi::failing_opt_move(templates::ffi::make_move_only(3))
        .err()
        .unwrap();
    assert_eq!("move failed", err.what());

    // The handwritten owning callback, the reference for a future extension.
    // `manual::Transform` is the Rust struct; the bridge refers to it.
    let offset = 7;
    let transform = manual::Transform::new(move |n| {
        manual::ffi::clear();
        n + offset
    });
    manual::ffi::install(Box::new(transform)).unwrap();
    assert_eq!(12, manual::ffi::invoke_saved(5).unwrap());
    assert_eq!(-1, manual::ffi::invoke_saved(5).unwrap());

    println!("ok");
}
