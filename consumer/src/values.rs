use std::sync::atomic::{AtomicUsize, Ordering};

#[cxx::bridge(namespace = "values")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/values.hpp");
        fn nested(v: Option<Option<i32>>) -> Option<Option<i32>>;
        fn some(v: i32) -> Option<i32>;
        fn bytes(v: Option<Vec<u8>>) -> Option<Vec<u8>>;
        fn text(v: Option<String>) -> Result<Option<String>>;
        fn owned(v: Option<Box<Probe>>, fail: bool) -> Result<Option<Box<Probe>>>;
        fn nested_owned(
            v: Option<Option<Box<Probe>>>,
            fail: bool,
        ) -> Result<Option<Option<Box<Probe>>>>;
        fn owner(v: Option<UniquePtr<CxxU16String>>) -> Option<UniquePtr<CxxU16String>>;
        fn native() -> &'static CxxOptional<i32>;
    }
    extern "Rust" {
        type Probe;
        fn rust_nested(v: Option<Option<i32>>) -> Option<Option<i32>>;
        fn rust_text(v: Option<String>) -> Result<Option<String>>;
        fn rust_owned(v: Option<Box<Probe>>) -> Option<Box<Probe>>;
        fn rust_nested_owned(v: Option<Option<Box<Probe>>>) -> Option<Option<Box<Probe>>>;
    }
}

static DROPS: AtomicUsize = AtomicUsize::new(0);
struct Probe;
impl Drop for Probe {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::SeqCst);
    }
}
fn rust_nested(v: Option<Option<i32>>) -> Option<Option<i32>> {
    v
}
fn rust_text(v: Option<String>) -> Result<Option<String>, &'static str> {
    if v.as_deref() == Some("fail") {
        return Err("rejected");
    }
    Ok(v)
}
fn rust_owned(v: Option<Box<Probe>>) -> Option<Box<Probe>> {
    v
}
fn rust_nested_owned(v: Option<Option<Box<Probe>>>) -> Option<Option<Box<Probe>>> {
    v
}

pub fn exercise() {
    for v in [None, Some(None), Some(Some(-123))] {
        assert_eq!(ffi::nested(v), v);
    }
    assert_eq!(ffi::some(0), Some(0));
    assert_eq!(ffi::native().as_ref(), Some(&3));
    let data = vec![3, 4, 0, 9];
    let ptr = data.as_ptr();
    let out = ffi::bytes(Some(data)).unwrap();
    assert_eq!(out.as_ptr(), ptr);
    assert_eq!(out, [3, 4, 0, 9]);
    assert!(ffi::text(None).unwrap().is_none());
    let text = String::from("a\0b");
    let ptr = text.as_ptr();
    let returned = ffi::text(Some(text)).unwrap().unwrap();
    assert_eq!(returned.as_ptr(), ptr);
    assert_eq!(returned, "a\0b");
    assert!(ffi::text(Some("fail".into())).is_err());
    assert!(ffi::owner(None).is_none());
    assert!(ffi::owner(Some(cxx::UniquePtr::null())).unwrap().is_null());
    let out = ffi::owned(Some(Box::new(Probe)), false).unwrap();
    assert!(out.is_some());
    assert_eq!(DROPS.load(Ordering::SeqCst), 0);
    drop(out);
    assert_eq!(DROPS.load(Ordering::SeqCst), 1);
    assert!(ffi::owned(Some(Box::new(Probe)), true).is_err());
    assert_eq!(DROPS.load(Ordering::SeqCst), 2);
    assert!(ffi::nested_owned(Some(Some(Box::new(Probe))), true).is_err());
    assert_eq!(DROPS.load(Ordering::SeqCst), 3);
    assert!(ffi::nested_owned(Some(None), true).is_err());
    assert_eq!(DROPS.load(Ordering::SeqCst), 3);
    assert!(ffi::nested_owned(None, true).is_err());
    assert_eq!(DROPS.load(Ordering::SeqCst), 3);
}
