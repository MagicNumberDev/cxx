#![allow(
    clippy::assertions_on_constants,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::float_cmp,
    clippy::needless_pass_by_value,
    clippy::unit_cmp
)]

use cxx::{CxxVector, SharedPtr, UniquePtr};
use cxx_test_suite::module::ffi2;
use cxx_test_suite::{R, cast, ffi};
use std::cell::Cell;
use std::ffi::CStr;
use std::panic::{self, RefUnwindSafe, UnwindSafe};
use std::ptr;

thread_local! {
    static CORRECT: Cell<bool> = const { Cell::new(false) };
}

// These tests assert C++ construction and destruction counters for the shared
// test types, so they must not run concurrently with each other.
static CXX_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct DropCounter(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[unsafe(no_mangle)]
extern "C" fn cxx_test_suite_set_correct() {
    CORRECT.with(|correct| correct.set(true));
}

macro_rules! check {
    ($run:expr) => {{
        CORRECT.with(|correct| correct.set(false));
        $run;
        assert!(CORRECT.with(Cell::get), "{}", stringify!($run));
    }};
}

#[test]
fn test_arc_across_bridges() {
    use cxx_test_suite::module::{OpaqueRust, ffi as owner};
    use std::sync::Arc;

    let value = Arc::new(OpaqueRust(42));
    let ptr = Arc::as_ptr(&value);
    let held = ffi::c_hold_arc(value);
    let weak = held.downgrade();
    assert_eq!(weak.strong_count(), 1);
    let copy = owner::c_upgrade_arc(weak.clone()).unwrap();
    assert_eq!(Arc::as_ptr(&copy), ptr);
    assert_eq!(copy.0, 42);
    assert_eq!(Arc::strong_count(&copy), 2);
    drop(copy);
    drop(held);
    assert!(owner::c_upgrade_arc(weak).is_none());
}

#[test]
fn test_c_return() {
    let shared = ffi::Shared { z: 2020 };
    let ns_shared = ffi::AShared { z: 2020 };
    let nested_ns_shared = ffi::ABShared { z: 2020 };

    assert_eq!(2020, ffi::c_return_primitive());
    assert_eq!(2020, ffi::c_return_shared().z);
    assert_eq!(2020, ffi::c_return_box().0);
    ffi::c_return_unique_ptr();
    ffi2::c_return_ns_unique_ptr();
    assert_eq!(2020, *ffi::c_return_ref(&shared));
    assert_eq!(2020, *ffi::c_return_ns_ref(&ns_shared));
    assert_eq!(2020, *ffi::c_return_nested_ns_ref(&nested_ns_shared));
    assert_eq!("2020", ffi::c_return_str(&shared));
    assert_eq!(
        b"2020\0",
        cast::c_char_to_unsigned(ffi::c_return_slice_char(&shared)),
    );
    assert_eq!("2020", ffi::c_return_rust_string());
    assert_eq!("Hello \u{fffd}World", ffi::c_return_rust_string_lossy());
    assert_eq!("2020", ffi::c_return_unique_ptr_string().to_str().unwrap());
    assert_eq!(c"2020", ffi::c_return_unique_ptr_string().as_c_str());
    assert_eq!(4, ffi::c_return_unique_ptr_vector_u8().len());
    assert!(4 <= ffi::c_return_unique_ptr_vector_u8().capacity());
    assert_eq!(
        200_u8,
        ffi::c_return_unique_ptr_vector_u8().into_iter().sum(),
    );
    assert_eq!(
        200.5_f64,
        ffi::c_return_unique_ptr_vector_f64().into_iter().sum(),
    );
    assert_eq!(2, ffi::c_return_unique_ptr_vector_shared().len());
    assert!(2 <= ffi::c_return_unique_ptr_vector_shared().capacity());
    assert_eq!(
        2021_usize,
        ffi::c_return_unique_ptr_vector_shared()
            .into_iter()
            .map(|o| o.z)
            .sum(),
    );
    assert_eq!(b"\x02\0\x02\0"[..], ffi::c_return_rust_vec_u8());
    assert_eq!([true, true, false][..], ffi::c_return_rust_vec_bool());
    assert_eq!(2020, ffi::c_return_identity(2020));
    assert_eq!(2021, ffi::c_return_sum(2020, 1));
    match ffi::c_return_enum(0) {
        enm @ ffi::Enum::AVal => assert_eq!(0, enm.repr),
        _ => assert!(false),
    }
    match ffi::c_return_enum(1) {
        enm @ ffi::Enum::BVal => assert_eq!(2020, enm.repr),
        _ => assert!(false),
    }
    match ffi::c_return_enum(2021) {
        enm @ ffi::Enum::LastVal => assert_eq!(2021, enm.repr),
        _ => assert!(false),
    }
    match ffi::c_return_ns_enum(0) {
        enm @ ffi::AEnum::AAVal => assert_eq!(0, enm.repr),
        _ => assert!(false),
    }
    match ffi::c_return_nested_ns_enum(2021) {
        enm @ ffi::ABEnum::ABCVal => assert_eq!(i32::MIN, enm.repr),
        _ => assert!(false),
    }
}

#[test]
fn test_c_try_return() {
    assert_eq!((), ffi::c_try_return_void().unwrap());
    assert_eq!(2020, ffi::c_try_return_primitive().unwrap());
    assert_eq!(
        "logic error",
        ffi::c_fail_return_primitive().unwrap_err().what(),
    );
    assert_eq!(2020, ffi::c_try_return_box().unwrap().0);
    assert_eq!("2020", *ffi::c_try_return_ref(&"2020".to_owned()).unwrap());
    assert_eq!("2020", ffi::c_try_return_str("2020").unwrap());
    assert_eq!(b"2020", ffi::c_try_return_sliceu8(b"2020").unwrap());
    assert_eq!("2020", ffi::c_try_return_rust_string().unwrap());
    assert_eq!("2020", &*ffi::c_try_return_unique_ptr_string().unwrap());
}

#[test]
fn test_c_take() {
    let unique_ptr = ffi::c_return_unique_ptr();
    let unique_ptr_ns = ffi2::c_return_ns_unique_ptr();

    check!(ffi::c_take_primitive(2020));
    check!(ffi::c_take_shared(ffi::Shared { z: 2020 }));
    check!(ffi::c_take_ns_shared(ffi::AShared { z: 2020 }));
    check!(ffi::ns_c_take_ns_shared(ffi::AShared { z: 2020 }));
    check!(ffi::c_take_nested_ns_shared(ffi::ABShared { z: 2020 }));
    check!(ffi::c_take_box(Box::new(R(2020))));
    check!(ffi::c_take_ref_c(&unique_ptr));
    check!(ffi2::c_take_ref_ns_c(&unique_ptr_ns));
    check!(cxx_test_suite::module::ffi::c_take_unique_ptr(unique_ptr));
    check!(ffi::c_take_str("2020"));
    check!(ffi::c_take_slice_char(cast::unsigned_to_c_char(b"2020")));
    check!(ffi::c_take_slice_shared(&[
        ffi::Shared { z: 2020 },
        ffi::Shared { z: 2021 },
    ]));
    let shared_sort_slice = &mut [
        ffi::Shared { z: 2 },
        ffi::Shared { z: 0 },
        ffi::Shared { z: 7 },
        ffi::Shared { z: 4 },
    ];
    check!(ffi::c_take_slice_shared_sort(shared_sort_slice));
    assert_eq!(shared_sort_slice[0].z, 0);
    assert_eq!(shared_sort_slice[1].z, 2);
    assert_eq!(shared_sort_slice[2].z, 4);
    assert_eq!(shared_sort_slice[3].z, 7);
    let r_sort_slice = &mut [R(2020), R(2050), R(2021)];
    check!(ffi::c_take_slice_r(r_sort_slice));
    check!(ffi::c_take_slice_r_sort(r_sort_slice));
    assert_eq!(r_sort_slice[0].0, 2020);
    assert_eq!(r_sort_slice[1].0, 2021);
    assert_eq!(r_sort_slice[2].0, 2050);
    check!(ffi::c_take_rust_string("2020".to_owned()));
    check!(ffi::c_take_unique_ptr_string(
        ffi::c_return_unique_ptr_string()
    ));
    let mut vector = ffi::c_return_unique_ptr_vector_u8();
    assert_eq!(vector.pin_mut().pop(), Some(9));
    check!(ffi::c_take_unique_ptr_vector_u8(vector));
    let mut vector = ffi::c_return_unique_ptr_vector_f64();
    vector.pin_mut().extend(Some(9.0));
    assert!(vector.pin_mut().capacity() >= 1);
    vector.pin_mut().reserve(100);
    assert!(vector.pin_mut().capacity() >= 101);
    check!(ffi::c_take_unique_ptr_vector_f64(vector));
    let mut vector = ffi::c_return_unique_ptr_vector_shared();
    vector.pin_mut().push(ffi::Shared { z: 9 });
    check!(ffi::c_take_unique_ptr_vector_shared(vector));
    check!(ffi::c_take_ref_vector(&ffi::c_return_unique_ptr_vector_u8()));
    let test_vec = [86_u8, 75_u8, 30_u8, 9_u8].to_vec();
    check!(ffi::c_take_rust_vec(test_vec.clone()));
    check!(ffi::c_take_rust_vec_index(test_vec.clone()));
    let shared_test_vec = vec![ffi::Shared { z: 1010 }, ffi::Shared { z: 1011 }];
    check!(ffi::c_take_rust_vec_shared(shared_test_vec.clone()));
    check!(ffi::c_take_rust_vec_shared_index(shared_test_vec.clone()));
    check!(ffi::c_take_rust_vec_shared_push(shared_test_vec.clone()));
    check!(ffi::c_take_rust_vec_shared_truncate(
        shared_test_vec.clone()
    ));
    check!(ffi::c_take_rust_vec_shared_clear(shared_test_vec.clone()));
    check!(ffi::c_take_rust_vec_shared_forward_iterator(
        shared_test_vec,
    ));
    let shared_sort_vec = vec![
        ffi::Shared { z: 2 },
        ffi::Shared { z: 0 },
        ffi::Shared { z: 7 },
        ffi::Shared { z: 4 },
    ];
    check!(ffi::c_take_rust_vec_shared_sort(shared_sort_vec));
    check!(ffi::c_take_ref_rust_vec(&test_vec));
    check!(ffi::c_take_ref_rust_vec_index(&test_vec));
    check!(ffi::c_take_ref_rust_vec_copy(&test_vec));
    check!(ffi::c_take_ref_shared_string(&ffi::SharedString {
        msg: "2020".to_owned()
    }));
    let ns_shared_test_vec = vec![ffi::AShared { z: 1010 }, ffi::AShared { z: 1011 }];
    check!(ffi::c_take_rust_vec_ns_shared(ns_shared_test_vec));
    let nested_ns_shared_test_vec = vec![ffi::ABShared { z: 1010 }, ffi::ABShared { z: 1011 }];
    check!(ffi::c_take_rust_vec_nested_ns_shared(
        nested_ns_shared_test_vec
    ));

    check!(ffi::c_take_enum(ffi::Enum::AVal));
    check!(ffi::c_take_ns_enum(ffi::AEnum::AAVal));
    check!(ffi::c_take_nested_ns_enum(ffi::ABEnum::ABAVal));
}

#[test]
fn test_c_callback() {
    fn callback(s: String) -> usize {
        if s == "2020" {
            cxx_test_suite_set_correct();
        }
        0
    }

    #[allow(clippy::ptr_arg)]
    fn callback_ref(s: &String) {
        if s == "2020" {
            cxx_test_suite_set_correct();
        }
    }

    fn callback_mut(s: &mut String) {
        if s == "2020" {
            cxx_test_suite_set_correct();
        }
    }

    check!(ffi::c_take_callback(callback));
    check!(ffi::c_take_callback_ref(callback_ref));
    check!(ffi::c_take_callback_ref_lifetime(callback_ref));
    check!(ffi::c_take_callback_mut(callback_mut));
}

#[test]
fn test_c_call_r() {
    fn cxx_run_test() {
        unsafe extern "C" {
            fn cxx_run_test() -> *const i8;
        }
        let failure = unsafe { cxx_run_test() };
        if !failure.is_null() {
            let msg = unsafe { CStr::from_ptr(failure.cast::<std::os::raw::c_char>().cast_mut()) };
            eprintln!("{}", msg.to_string_lossy());
        }
    }
    check!(cxx_run_test());
}

#[test]
fn test_c_method_calls() {
    let mut unique_ptr = ffi::c_return_unique_ptr();

    let old_value = unique_ptr.get();
    assert_eq!(2020, old_value);
    assert_eq!(2021, unique_ptr.pin_mut().set(2021));
    assert_eq!(2021, unique_ptr.get());
    assert_eq!(2021, unique_ptr.get2());
    assert_eq!(2021, *unique_ptr.getRef());
    assert_eq!(2021, unsafe { &mut *unique_ptr.as_mut_ptr() }.get());
    assert_eq!(2021, unsafe { &*unique_ptr.as_ptr() }.get());
    assert_eq!(2021, *unique_ptr.pin_mut().getMut());
    assert_eq!(2022, unique_ptr.pin_mut().set_succeed(2022).unwrap());
    assert!(unique_ptr.pin_mut().get_fail().is_err());
    assert_eq!(2021, ffi::Shared { z: 0 }.c_method_on_shared());
    assert_eq!(2022, *ffi::Shared { z: 2022 }.c_method_ref_on_shared());
    assert_eq!(2023, *ffi::Shared { z: 2023 }.c_method_mut_on_shared());
    assert_eq!(2025, ffi::Shared::c_static_method_on_shared());
    assert_eq!(2026, ffi::C::c_static_method());

    let val = 42;
    let mut array = ffi::WithArray {
        a: [0, 0, 0, 0],
        b: ffi::Buffer::default(),
    };
    array.c_set_array(val);
    assert_eq!(array.a.len() as i32 * val, array.r_get_array_sum());

    R(2020).c_member_function_on_rust_type();
}

#[test]
fn test_shared_ptr_weak_ptr() {
    let shared_ptr = ffi::c_return_shared_ptr();
    let weak_ptr = SharedPtr::downgrade(&shared_ptr);
    assert_eq!(1, ffi::c_get_use_count(&weak_ptr));

    assert!(!weak_ptr.upgrade().is_null());
    assert_eq!(1, ffi::c_get_use_count(&weak_ptr));

    drop(shared_ptr);
    assert_eq!(0, ffi::c_get_use_count(&weak_ptr));
    assert!(weak_ptr.upgrade().is_null());
}

#[test]
fn test_unique_to_shared_ptr_string() {
    let unique = ffi::c_return_unique_ptr_string();
    let ptr = ptr::addr_of!(*unique);
    let shared = SharedPtr::from(unique);
    assert_eq!(ptr::addr_of!(*shared), ptr);
    assert_eq!(*shared, *"2020");
}

#[test]
fn test_unique_to_shared_ptr_cpp_type() {
    let unique = ffi::c_return_unique_ptr();
    let ptr = ptr::addr_of!(*unique);
    let shared = SharedPtr::from(unique);
    assert_eq!(ptr::addr_of!(*shared), ptr);
}

#[test]
fn test_unique_to_shared_ptr_null() {
    let unique = UniquePtr::<ffi::C>::null();
    assert!(unique.is_null());
    let shared = SharedPtr::from(unique);
    assert!(shared.is_null());
}

#[test]
fn test_shared_ptr_from_raw() {
    let shared = unsafe { SharedPtr::<ffi::C>::from_raw(ptr::null_mut()) };
    assert!(shared.is_null());
}

#[test]
#[should_panic = "tests::Undefined is not destructible"]
fn test_shared_ptr_from_raw_undefined() {
    unsafe { SharedPtr::<ffi::Undefined>::from_raw(ptr::null_mut()) };
}

#[test]
#[should_panic = "tests::Private is not destructible"]
fn test_shared_ptr_from_raw_private() {
    unsafe { SharedPtr::<ffi::Private>::from_raw(ptr::null_mut()) };
}

#[test]
#[should_panic = "tests::Unmovable is not move constructible"]
fn test_vector_reserve_unmovable() {
    let mut vector = CxxVector::<ffi::Unmovable>::new();
    vector.pin_mut().reserve(10);
}

#[test]
fn test_c_ns_method_calls() {
    let unique_ptr = ffi2::ns_c_return_unique_ptr_ns();

    let old_value = unique_ptr.get();
    assert_eq!(1000, old_value);
}

#[test]
fn test_enum_representations() {
    assert_eq!(0, ffi::Enum::AVal.repr);
    assert_eq!(2020, ffi::Enum::BVal.repr);
    assert_eq!(2021, ffi::Enum::LastVal.repr);
}

#[test]
fn test_enum_default() {
    assert_eq!(ffi::Enum::BVal, ffi::Enum::default());
}

#[test]
fn test_struct_repr_align() {
    assert_eq!(4, std::mem::align_of::<ffi::OveralignedStruct>());
}

#[test]
fn test_debug() {
    assert_eq!("Shared { z: 1 }", format!("{:?}", ffi::Shared { z: 1 }));
    assert_eq!("BVal", format!("{:?}", ffi::Enum::BVal));
    assert_eq!("Enum(9)", format!("{:?}", ffi::Enum { repr: 9 }));
}

#[unsafe(no_mangle)]
extern "C" fn cxx_test_suite_get_box() -> *mut R {
    Box::into_raw(Box::new(R(2020usize)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cxx_test_suite_r_is_correct(r: *const R) -> bool {
    unsafe { (*r).0 == 2020 }
}

#[test]
fn test_rust_name_attribute() {
    assert_eq!("2020", ffi::i32_overloaded_function(2020));
    assert_eq!("2020", ffi::str_overloaded_function("2020"));
    let unique_ptr = ffi::c_return_unique_ptr();
    assert_eq!("2020", unique_ptr.i32_overloaded_method(2020));
    assert_eq!("2020", unique_ptr.str_overloaded_method("2020"));
}

#[test]
fn test_extern_trivial() {
    let mut d = ffi2::c_return_trivial();
    check!(ffi2::c_take_trivial_ref(&d));
    check!(d.c_take_trivial_ref_method());
    check!(d.c_take_trivial_mut_ref_method());
    check!(ffi2::c_take_trivial(d));
    let mut d = ffi2::c_return_trivial_ptr();
    check!(d.c_take_trivial_ref_method());
    check!(d.c_take_trivial_mut_ref_method());
    check!(ffi2::c_take_trivial_ptr(d));
    cxx::UniquePtr::new(ffi2::D { d: 42 });
    let d = ffi2::ns_c_return_trivial();
    check!(ffi2::ns_c_take_trivial(d));

    let g = ffi2::c_return_trivial_ns();
    check!(ffi2::c_take_trivial_ns_ref(&g));
    check!(ffi2::c_take_trivial_ns(g));
    let g = ffi2::c_return_trivial_ns_ptr();
    check!(ffi2::c_take_trivial_ns_ptr(g));
    cxx::UniquePtr::new(ffi2::G { g: 42 });
}

#[test]
fn test_extern_opaque() {
    let mut e = ffi2::c_return_opaque_ptr();
    check!(ffi2::c_take_opaque_ref(e.as_ref().unwrap()));
    check!(e.c_take_opaque_ref_method());
    check!(e.pin_mut().c_take_opaque_mut_ref_method());
    check!(ffi2::c_take_opaque_ptr(e));

    let f = ffi2::c_return_ns_opaque_ptr();
    check!(ffi2::c_take_opaque_ns_ref(f.as_ref().unwrap()));
    check!(ffi2::c_take_opaque_ns_ptr(f));
}

#[test]
fn test_template_instance() {
    use cxx_test_suite::module::templates;
    use cxx_test_suite::templates_ref;

    let _guard = CXX_TEST_LOCK.lock().unwrap();
    assert_eq!(0, templates::c_template_live_handles());

    // An instance is borrowed and pinned like any other opaque C++ type, and
    // is the same type through a second bridge module that names the same
    // instance by other local names.
    let mut handle = templates::c_template_make_handle(7);
    assert_eq!(1, templates::c_template_live_handles());
    assert_eq!(7, templates::c_template_handle_value(&handle));
    assert_eq!(7, templates_ref::c_template_handle_value_ref(&handle));
    assert_eq!(8, templates::c_template_handle_set(handle.pin_mut(), 8));
    assert_eq!(8, templates::c_template_handle_value(&handle));

    // Instances of instances, and a template with more than one argument.
    // Together with the handle from before, three more instances are alive.
    let nested = templates::c_template_make_nested(1);
    assert_eq!(4, templates::c_template_live_handles());
    assert_eq!(1 + 2, templates::c_template_nested_value(&nested));
    drop(nested);
    assert_eq!(1, templates::c_template_live_handles());

    // Moving the instance into C++ moves its ownership too.
    assert_eq!(8, templates::c_template_take_handle(handle));
    assert_eq!(0, templates::c_template_live_handles());
}

#[test]
fn test_raw_ptr() {
    let c = ffi::c_return_mut_ptr(2023);
    let mut c_unique = unsafe { cxx::UniquePtr::from_raw(c) };
    assert_eq!(2023, c_unique.pin_mut().set_succeed(2023).unwrap());
    // c will be dropped as it's now in a UniquePtr

    let c2 = ffi::c_return_mut_ptr(2024);
    assert_eq!(2024, unsafe { ffi::c_take_const_ptr(c2) });
    assert_eq!(2024, unsafe { ffi::c_take_mut_ptr(c2) }); // deletes c2

    let c3 = ffi::c_return_const_ptr(2025);
    assert_eq!(2025, unsafe { ffi::c_take_const_ptr(c3) });
    assert_eq!(2025, unsafe { ffi::c_take_mut_ptr(c3.cast_mut()) }); // deletes c3
}

#[test]
#[allow(clippy::items_after_statements, clippy::no_effect_underscore_binding)]
fn test_unwind_safe() {
    fn inspect(_c: &ffi::C) {}
    let _unwind_safe = |c: UniquePtr<ffi::C>| panic::catch_unwind(|| drop(c));
    let _ref_unwind_safe = |c: &ffi::C| panic::catch_unwind(|| inspect(c));

    fn require_unwind_safe<T: UnwindSafe>() {}
    require_unwind_safe::<ffi::C>();

    fn require_ref_unwind_safe<T: RefUnwindSafe>() {}
    require_ref_unwind_safe::<ffi::C>();
}

#[test]
fn test_native_return() {
    use cxx_test_suite::module::native_return;

    let _guard = CXX_TEST_LOCK.lock().unwrap();
    assert_eq!(0, native_return::c_native_live());

    // The overload taking u32 returns the native type; an int64_t overload
    // with the same name returns the bridge's shared_ptr directly.
    let shared = native_return::c_native_make_shared(11).unwrap();
    assert_eq!(11, shared.value());
    assert_eq!(1, native_return::c_native_shared_use_count());
    assert!(!native_return::c_native_shared_expired());

    // The control block made by lower is the one transferred to Rust.
    let clone = shared.clone();
    assert_eq!(2, native_return::c_native_shared_use_count());
    drop(clone);
    assert_eq!(1, native_return::c_native_shared_use_count());
    drop(shared);
    assert_eq!(0, native_return::c_native_shared_use_count());
    assert!(native_return::c_native_shared_expired());

    let unique = native_return::c_native_make_unique(12).unwrap();
    assert_eq!(12, unique.value());
    assert_eq!(0, native_return::c_native_live());

    // Member functions keep their const receiver and select the overload by
    // parameter type too.
    let source = native_return::c_native_make_source(100);
    assert_eq!(107, source.lookup(7).unwrap().value());
    assert_eq!(107, source.lookup_unique(7).unwrap().value());

    // The native call throws before lower runs.
    let err = native_return::c_native_make_shared_throws(0).err().unwrap();
    assert_eq!("native threw", err.what());
    assert_eq!(0, native_return::c_native_live());

    // lower throws after the native value was created; it is still destroyed.
    let err = native_return::c_native_make_shared_lower_throws(0)
        .err()
        .unwrap();
    assert_eq!("lower threw", err.what());
    assert_eq!(0, native_return::c_native_live());

    let err = source.lookup_throws(0).err().unwrap();
    assert_eq!("method threw", err.what());
}

// Distinguish an abort at the intended boundary from a failed setup, a
// normal test panic (exit 101), or an unexpected return from the FFI call.
const UNEXPECTED_RETURN: i32 = 86;

fn assert_boundary_abort(test: &str, env: &str, mode: &str, marker: &str) {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(env, mode)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let status = output.status;
    assert_ne!(status.code(), Some(UNEXPECTED_RETURN), "{mode} returned");
    assert!(
        stderr.contains(marker),
        "{mode} not reached: {status}: {stderr}"
    );
    assert!(
        !status.success() && status.code() != Some(101),
        "{status}: {stderr}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(6), "expected SIGABRT: {status}");
    }
    #[cfg(windows)]
    {
        // CRT abort or STATUS_STACK_BUFFER_OVERRUN (fast fail).
        const FAST_FAIL: i32 = 0xc000_0409_u32 as i32;
        assert!(
            matches!(status.code(), Some(3 | FAST_FAIL)),
            "{status}: {stderr}"
        );
    }
}

/// trycatch only catches `std::exception`. Any other exception escapes the
/// noexcept shim and terminates, which is observable only in another process.
#[test]
fn test_native_return_non_std_exception_terminates() {
    use cxx_test_suite::module::native_return;

    if std::env::var_os("CXX_TEST_NATIVE_RETURN_NON_STD").is_some() {
        let _ = native_return::c_native_make_shared_non_std_throws(0);
        std::process::exit(UNEXPECTED_RETURN);
    }

    assert_boundary_abort(
        "test_native_return_non_std_exception_terminates",
        "CXX_TEST_NATIVE_RETURN_NON_STD",
        "1",
        "CXX_TEST_NON_STD_THROW",
    );
}

#[test]
fn test_native_arg() {
    use cxx_test_suite::module::native_arg;

    let _guard = CXX_TEST_LOCK.lock().unwrap();
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // The converted declaration binds the native `ArgBox<ArgNode>` overload;
    // the plain one binds `std::shared_ptr<ArgNode>`.
    let shared = native_arg::c_arg_make_shared(21);
    native_arg::c_arg_save(shared).unwrap();
    assert_eq!(1, native_arg::c_arg_last_overload());
    assert_eq!(21, native_arg::c_arg_last_id());

    let shared = native_arg::c_arg_make_shared(22);
    native_arg::c_arg_save_shared(shared).unwrap();
    assert_eq!(2, native_arg::c_arg_last_overload());
    assert_eq!(22, native_arg::c_arg_last_id());

    // The control block is the one Rust passed: lift observed a single owner
    // and consuming it released the block.
    let shared = native_arg::c_arg_make_shared(23);
    let weak = shared.downgrade();
    native_arg::c_arg_save(shared).unwrap();
    assert_eq!(1, native_arg::c_arg_lift_use_count());
    assert!(native_arg::c_arg_shared_expired());
    assert!(weak.upgrade().is_null());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // Two codecs with the same Repr keep their own null policy.
    let null = cxx::SharedPtr::<native_arg::ArgNode>::null();
    native_arg::c_arg_allow_null(null).unwrap();
    assert_eq!(0, native_arg::c_arg_last_id());
    let null = cxx::SharedPtr::<native_arg::ArgNode>::null();
    let err = native_arg::c_arg_deny_null(null).unwrap_err();
    assert_eq!("null node", err.what());

    // First lift throws: the second argument was already taken over by its
    // RAII owner and is released; the target is not called.
    let targets = native_arg::c_arg_target_calls();
    let err = native_arg::c_arg_pair(
        native_arg::c_arg_make_shared(0),
        native_arg::c_arg_make_unique(1),
    )
    .unwrap_err();
    assert_eq!("first lift threw", err.what());
    assert_eq!(targets, native_arg::c_arg_target_calls());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // Second lift throws: the first lifted native value is destroyed.
    let err = native_arg::c_arg_pair(
        native_arg::c_arg_make_shared(1),
        native_arg::c_arg_make_unique(0),
    )
    .unwrap_err();
    assert_eq!("second lift threw", err.what());
    assert_eq!(targets, native_arg::c_arg_target_calls());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // The target throws after both lifts ran.
    let err = native_arg::c_arg_save_throws(native_arg::c_arg_make_shared(0)).unwrap_err();
    assert_eq!("target threw", err.what());
    assert_eq!(targets + 1, native_arg::c_arg_target_calls());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // Success path with two converted arguments.
    native_arg::c_arg_pair(
        native_arg::c_arg_make_shared(3),
        native_arg::c_arg_make_unique(4),
    )
    .unwrap();
    assert_eq!(targets + 2, native_arg::c_arg_target_calls());
    assert_eq!(3, native_arg::c_arg_pair_first());
    assert_eq!(4, native_arg::c_arg_pair_second());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // Native argument and native return together.
    let value = native_arg::c_arg_roundtrip(native_arg::c_arg_make_shared(10)).unwrap();
    assert_eq!(11, value.value());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(1, native_arg::c_arg_node_live());
    drop(value);
    assert_eq!(0, native_arg::c_arg_node_live());

    // lower throws after the target ran.
    let err = native_arg::c_arg_lower_throws(native_arg::c_arg_make_shared(5))
        .err()
        .unwrap();
    assert_eq!("lower threw", err.what());
    assert_eq!(0, native_arg::c_arg_live());
    assert_eq!(0, native_arg::c_arg_node_live());

    // A mutable lvalue-reference Native is passed as an lvalue, selects the
    // reference overload, and writes through to the stable external slot.
    native_arg::c_arg_ref_target(41).unwrap();
    assert_eq!(1, native_arg::c_arg_ref_overload());
    assert_eq!(1, native_arg::c_arg_ref_address_matches());
    assert_eq!(42, native_arg::c_arg_ref_slot());

    // A const lvalue-reference Native selects the const-reference overload
    // instead of the rvalue-reference overload.
    assert_eq!(9, native_arg::c_arg_const_ref_target(9).unwrap());
    assert_eq!(1, native_arg::c_arg_ref_overload());
    assert_eq!(1, native_arg::c_arg_ref_address_matches());
    assert_eq!(9, native_arg::c_arg_ref_slot());

    // An exception after lift still runs on the stable slot, without leaks.
    let err = native_arg::c_arg_ref_target_throws(7).unwrap_err();
    assert_eq!("ref target threw", err.what());
    assert_eq!(8, native_arg::c_arg_ref_slot());
    assert_eq!(0, native_arg::c_arg_live());
    let calls = native_arg::c_arg_target_calls();
    let err = native_arg::c_arg_ref_lift_throws(0).unwrap_err();
    assert_eq!("ref lift threw", err.what());
    assert_eq!(calls, native_arg::c_arg_target_calls());

    // Reference-valued returns are lowered immediately from the stable slot.
    let lower_matches = native_arg::c_arg_lower_address_matches();
    assert_eq!(13, native_arg::c_arg_ref_return_const(13).unwrap());
    assert_eq!(lower_matches + 1, native_arg::c_arg_lower_address_matches());
    assert_eq!(14, native_arg::c_arg_ref_return_mut(14).unwrap());
    assert_eq!(lower_matches + 2, native_arg::c_arg_lower_address_matches());
    assert_eq!(14, native_arg::c_arg_ref_slot());
}

#[test]
fn test_callback() {
    use cxx_test_suite::module::Transform;
    use cxx_test_suite::module::callback;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _guard = CXX_TEST_LOCK.lock().unwrap();
    let drops = Arc::new(AtomicUsize::new(0));

    // Saved and called after the installing scope is gone.
    {
        let counter = DropCounter(drops.clone());
        let offset = 7;
        let transform = Box::new(Transform::new(move |n| {
            let _keep = &counter;
            n + offset
        }));
        callback::c_callback_install(transform).unwrap();
    }
    assert!(callback::c_callback_has_value());
    assert_eq!(12, callback::c_callback_invoke(5).unwrap());
    assert_eq!(0, drops.load(Ordering::SeqCst));

    // Copying the std::function and destroying the original slot keeps the
    // closure alive in the copy.
    callback::c_callback_copy_saved();
    callback::c_callback_clear();
    assert!(!callback::c_callback_has_value());
    assert!(callback::c_callback_has_copy());
    assert_eq!(0, drops.load(Ordering::SeqCst));
    assert_eq!(12, callback::c_callback_invoke_copy(5).unwrap());
    callback::c_callback_clear_copy();
    assert_eq!(1, drops.load(Ordering::SeqCst));

    // Replacing the callback drops the previous closure.
    let old_drops = Arc::new(AtomicUsize::new(0));
    let old = DropCounter(old_drops.clone());
    callback::c_callback_install(Box::new(Transform::new(move |n| {
        let _keep = &old;
        n + 1
    })))
    .unwrap();
    let new_drops = Arc::new(AtomicUsize::new(0));
    let new = DropCounter(new_drops.clone());
    callback::c_callback_replace(Box::new(Transform::new(move |n| {
        let _keep = &new;
        n + 2
    })))
    .unwrap();
    assert_eq!(1, old_drops.load(Ordering::SeqCst));
    assert_eq!(0, new_drops.load(Ordering::SeqCst));
    assert_eq!(7, callback::c_callback_invoke(5).unwrap());
    callback::c_callback_clear();
    assert_eq!(1, new_drops.load(Ordering::SeqCst));
}

// Overwriting the last copy can run a destructor which reenters the slot.
#[test]
fn test_callback_copy_reentrant_drop() {
    use cxx_test_suite::module::{Transform, callback};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ReenterOnDrop(Arc<AtomicBool>);
    impl Drop for ReenterOnDrop {
        fn drop(&mut self) {
            self.0
                .store(!callback::c_callback_has_copy(), Ordering::SeqCst);
        }
    }

    let _guard = CXX_TEST_LOCK.lock().unwrap();
    let dropped = Arc::new(AtomicBool::new(false));
    let captured = ReenterOnDrop(dropped.clone());
    callback::c_callback_install(Box::new(Transform::new(move |n| {
        let _keep = &captured;
        n
    })))
    .unwrap();
    callback::c_callback_copy_saved();
    callback::c_callback_clear();
    assert!(!dropped.load(Ordering::SeqCst));
    callback::c_callback_copy_saved();
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn test_callback_reentrant_and_concurrent() {
    use cxx_test_suite::module::Transform;
    use cxx_test_suite::module::callback;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _guard = CXX_TEST_LOCK.lock().unwrap();

    // A callback that unregisters itself while running: the slot is cleared
    // reentrantly, the in-flight call keeps its own strong reference, and the
    // closure is dropped when that call returns.
    let self_drops = Arc::new(AtomicUsize::new(0));
    let counter = DropCounter(self_drops.clone());
    callback::c_callback_install(Box::new(Transform::new(move |n| {
        let _keep = &counter;
        callback::c_callback_clear();
        n + 1
    })))
    .unwrap();
    assert_eq!(6, callback::c_callback_invoke(5).unwrap());
    assert_eq!(1, self_drops.load(Ordering::SeqCst));
    assert!(!callback::c_callback_has_value());
    let err = callback::c_callback_invoke(5).unwrap_err();
    assert_eq!("no callback", err.what());

    // Concurrent calls on different copies of the callback.
    let concurrent_drops = Arc::new(AtomicUsize::new(0));
    let counter = DropCounter(concurrent_drops.clone());
    callback::c_callback_install(Box::new(Transform::new(move |n| {
        let _keep = &counter;
        n + 100
    })))
    .unwrap();
    callback::c_callback_copy_saved();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for n in 0..100 {
                assert_eq!(n + 100, callback::c_callback_invoke(n).unwrap());
            }
        });
        scope.spawn(|| {
            for n in 0..100 {
                assert_eq!(n + 101, callback::c_callback_invoke_copy(n + 1).unwrap());
            }
        });
    });
    assert_eq!(0, concurrent_drops.load(Ordering::SeqCst));
    callback::c_callback_clear();
    assert_eq!(0, concurrent_drops.load(Ordering::SeqCst));
    // The last copy is released on another thread.
    std::thread::spawn(callback::c_callback_clear_copy)
        .join()
        .unwrap();
    assert_eq!(1, concurrent_drops.load(Ordering::SeqCst));

    // The C++ install throws after taking ownership of the callback.
    let throw_drops = Arc::new(AtomicUsize::new(0));
    let counter = DropCounter(throw_drops.clone());
    let err = callback::c_callback_install_throws(Box::new(Transform::new(move |n| {
        let _keep = &counter;
        n
    })))
    .unwrap_err();
    assert_eq!("install failed", err.what());
    assert_eq!(1, throw_drops.load(Ordering::SeqCst));
    assert!(!callback::c_callback_has_value());
}

/// A panic in a callback call or in a captured destructor must not unwind
/// across the FFI boundary; it terminates the process, observable in a child.
#[test]
fn test_callback_panic_terminates() {
    use cxx_test_suite::module::Transform;
    use cxx_test_suite::module::callback;

    struct PanicOnDrop;

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("captured drop panicked");
        }
    }

    match std::env::var("CXX_TEST_CALLBACK_PANIC").as_deref() {
        Ok("invoke") => {
            callback::c_callback_install(Box::new(Transform::new(|_| -> i32 {
                panic!("callback panicked");
            })))
            .unwrap();
            let _ = callback::c_callback_invoke(1);
            std::process::exit(UNEXPECTED_RETURN);
        }
        Ok("drop") => {
            let captured = PanicOnDrop;
            callback::c_callback_install(Box::new(Transform::new(move |n| {
                let _keep = &captured;
                n
            })))
            .unwrap();
            callback::c_callback_clear();
            std::process::exit(UNEXPECTED_RETURN);
        }
        _ => {}
    }

    for (mode, marker) in [
        ("invoke", "callback panicked"),
        ("drop", "captured drop panicked"),
    ] {
        assert_boundary_abort(
            "test_callback_panic_terminates",
            "CXX_TEST_CALLBACK_PANIC",
            mode,
            marker,
        );
    }
}

#[test]
fn test_cxx_function() {
    use cxx_test_suite::module::templates;

    let _guard = CXX_TEST_LOCK.lock().unwrap();
    let add7 = templates::c_cxx_fn_make(7);
    assert!(templates::c_cxx_fn_has_value(&add7));
    assert_eq!(12, templates::c_cxx_fn_call(&add7, 5).unwrap());

    // Copying shares the function; the original can be dropped.
    let copy = templates::c_cxx_fn_try_clone(&add7).unwrap();
    drop(add7);
    assert_eq!(12, templates::c_cxx_fn_call(&copy, 5).unwrap());

    // Empty function: optional clone becomes null, non-null contracts error.
    let empty = templates::c_cxx_fn_make_empty();
    assert!(!templates::c_cxx_fn_has_value(&empty));
    assert!(templates::c_cxx_fn_clone_optional(&empty).is_null());
    let err = templates::c_cxx_fn_try_clone(&empty).err().unwrap();
    assert_eq!("empty function", err.what());
    let err = templates::c_cxx_fn_call(&empty, 5).unwrap_err();
    assert_eq!("empty function", err.what());

    // A throwing function is reported through Result.
    let throws = templates::c_cxx_fn_make_throws();
    let err = templates::c_cxx_fn_call(&throws, 5).unwrap_err();
    assert_eq!("function threw", err.what());

    // Combined sample: void(const Handle<C>&, int32_t), called with a borrowed
    // handle for this call only.
    let handle = templates::c_template_make_handle(9);
    let function = templates::c_handle_fn_make();
    assert!(templates::c_handle_fn_has_value(&function));
    templates::c_handle_fn_call(&function, &handle, 42).unwrap();
    assert_eq!(9, templates::c_handle_fn_last_handle());
    assert_eq!(42, templates::c_handle_fn_last_n());

    let empty = templates::c_handle_fn_make_empty();
    assert!(!templates::c_handle_fn_has_value(&empty));
    let err = templates::c_handle_fn_call(&empty, &handle, 1).unwrap_err();
    assert_eq!("empty function", err.what());
    let throws = templates::c_handle_fn_make_throws();
    let err = templates::c_handle_fn_call(&throws, &handle, 1).unwrap_err();
    assert_eq!("handle function threw", err.what());
}
