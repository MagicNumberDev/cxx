use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[cxx::bridge(namespace = "outcome")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/outcome.hpp");

        fn same(v: Result<i32, i32>) -> Result<i32, i32>;
        fn status(v: Result<(), String>) -> Result<(), String>;
        fn status_ok() -> Result<(), String>;
        fn buffer(v: Result<Vec<u8>, Arc<i64>>) -> Result<Vec<u8>, Arc<i64>>;
        fn nested_missing(
            v: Option<Result<Option<i32>, Option<i32>>>,
        ) -> Option<Result<Option<i32>, Option<i32>>>;
        fn cxx_checked(v: Result<i32, i32>, fail: bool) -> Result<Result<i32, i32>>;
        fn rust_exception(
            v: Result<Box<Probe>, Box<Probe>>,
            fail: bool,
        ) -> Result<Result<i32, i32>>;
        fn owned(v: Result<Box<Probe>, Box<Probe>>) -> Result<Box<Probe>, Box<Probe>>;
        fn owned_checked(
            v: Result<Box<Probe>, Box<Probe>>,
            fail: bool,
        ) -> Result<Result<Box<Probe>, Box<Probe>>>;
    }

    extern "Rust" {
        type Probe;

        fn rust_same(v: Result<i32, i32>) -> Result<i32, i32>;
        fn rust_status(v: Result<(), String>) -> Result<(), String>;
        fn rust_buffer(v: Result<Vec<u8>, Arc<i64>>) -> Result<Vec<u8>, Arc<i64>>;
        fn rust_nested_missing(
            v: Option<Result<Option<i32>, Option<i32>>>,
        ) -> Option<Result<Option<i32>, Option<i32>>>;
        fn rust_checked(v: Result<i32, i32>) -> Result<i32, i32>;
        fn rust_outer(
            v: Result<Box<Probe>, Box<Probe>>,
            fail: bool,
        ) -> Result<Result<Box<Probe>, Box<Probe>>>;
        fn rust_owned(v: Result<Box<Probe>, Box<Probe>>) -> Result<Box<Probe>, Box<Probe>>;
    }
}

static DROPS: AtomicUsize = AtomicUsize::new(0);

struct Probe;

impl Drop for Probe {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

fn rust_same(v: Result<i32, i32>) -> Result<i32, i32> {
    v
}

fn rust_status(v: Result<(), String>) -> Result<(), String> {
    v
}

fn rust_buffer(v: Result<Vec<u8>, Arc<i64>>) -> Result<Vec<u8>, Arc<i64>> {
    v
}

fn rust_nested_missing(
    v: Option<Result<Option<i32>, Option<i32>>>,
) -> Option<Result<Option<i32>, Option<i32>>> {
    v
}

fn rust_checked(v: Result<i32, i32>) -> Result<i32, i32> {
    v
}

fn rust_outer(
    v: Result<Box<Probe>, Box<Probe>>,
    fail: bool,
) -> Result<Result<Box<Probe>, Box<Probe>>, &'static str> {
    if fail {
        Err("rust outer failure")
    } else {
        Ok(v)
    }
}

fn rust_owned(v: Result<Box<Probe>, Box<Probe>>) -> Result<Box<Probe>, Box<Probe>> {
    v
}

pub fn exercise() {
    let initial = DROPS.load(Ordering::SeqCst);

    // T and E have the same type; the active branch and payload stay distinct.
    assert_eq!(ffi::same(Ok(7)), Ok(17));
    assert_eq!(ffi::same(Err(7)), Err(27));
    assert_eq!(ffi::same(Ok(-5)), Ok(5));
    assert_eq!(ffi::same(Err(-5)), Err(15));

    assert_eq!(ffi::status(Ok(())), Ok(()));
    // C++ constructs the unit success and moves the Rust reply over an error.
    assert_eq!(ffi::status_ok(), Ok(()));
    let message = String::from("failed\0retry");
    let address = message.as_ptr();
    let returned = ffi::status(Err(message)).unwrap_err();
    assert_eq!(returned, "failed\0retry");
    assert_eq!(returned.as_ptr(), address);
    let bytes = vec![0, 1, 255];
    let address = bytes.as_ptr();
    let returned = ffi::buffer(Ok(bytes)).unwrap();
    assert_eq!(returned, [0, 1, 255]);
    assert_eq!(returned.as_ptr(), address);
    let error = Arc::new(-37);
    let returned = ffi::buffer(Err(error.clone())).unwrap_err();
    assert!(Arc::ptr_eq(&returned, &error));
    assert_eq!(Arc::strong_count(&error), 2);
    drop(returned);
    assert_eq!(Arc::strong_count(&error), 1);

    // Recursive Option/Result nesting distinguishes a missing outer value from
    // an inactive inner Option in either Result branch.
    assert_eq!(ffi::nested_missing(None), None);
    assert_eq!(ffi::nested_missing(Some(Ok(None))), Some(Ok(None)));
    assert_eq!(
        ffi::nested_missing(Some(Ok(Some(-11)))),
        Some(Ok(Some(-11)))
    );
    assert_eq!(ffi::nested_missing(Some(Err(None))), Some(Err(None)));
    assert_eq!(
        ffi::nested_missing(Some(Err(Some(13)))),
        Some(Err(Some(13)))
    );

    // Result<Result<T, E>> keeps the outer exception protocol separate from
    // the inner business Result.
    assert_eq!(ffi::cxx_checked(Ok(3), false).unwrap(), Ok(3));
    assert_eq!(ffi::cxx_checked(Err(4), false).unwrap(), Err(4));
    let err = ffi::cxx_checked(Ok(5), true).err().expect("C++ exception");
    assert_eq!(err.what(), "cxx checked failure");

    // Bare business Results own Box<Probe> without dropping it during the
    // round trip; dropping the returned Result releases it exactly once.
    let out = ffi::owned(Ok(Box::new(Probe)));
    assert!(out.is_ok());
    assert_eq!(DROPS.load(Ordering::SeqCst), initial);
    drop(out);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 1);

    let out = ffi::owned(Err(Box::new(Probe)));
    assert!(out.is_err());
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 1);
    drop(out);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 2);

    let out = ffi::owned_checked(Ok(Box::new(Probe)), false).unwrap();
    assert!(out.is_ok());
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 2);
    drop(out);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 3);

    let out = ffi::owned_checked(Err(Box::new(Probe)), false).unwrap();
    assert!(out.is_err());
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 3);
    drop(out);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 4);

    // A C++ exception unwinds the returned business Result in C++, destroying
    // its Box exactly once before Rust observes cxx::Exception.
    let err = ffi::owned_checked(Ok(Box::new(Probe)), true)
        .err()
        .expect("C++ exception with owned ok");
    assert_eq!(err.what(), "owned cxx failure");
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 5);

    let err = ffi::owned_checked(Err(Box::new(Probe)), true)
        .err()
        .expect("C++ exception with owned err");
    assert_eq!(err.what(), "owned cxx failure");
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 6);

    // Rust's outer error becomes rust::Error in C++, where it is caught and
    // distinguished from a normally returned business Result. The Box in the
    // moved argument is destroyed exactly once on the Rust side.
    let inner = ffi::rust_exception(Ok(Box::new(Probe)), false).unwrap();
    assert_eq!(inner.unwrap(), 1);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 7);

    let inner = ffi::rust_exception(Err(Box::new(Probe)), false).unwrap();
    assert_eq!(inner.unwrap_err(), 2);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 8);

    let inner = ffi::rust_exception(Ok(Box::new(Probe)), true).unwrap();
    assert_eq!(inner.unwrap_err(), -7);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 9);

    let inner = ffi::rust_exception(Err(Box::new(Probe)), true).unwrap();
    assert_eq!(inner.unwrap_err(), -7);
    assert_eq!(DROPS.load(Ordering::SeqCst), initial + 10);
}
