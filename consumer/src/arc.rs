use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

#[cxx::bridge(namespace = "arc_demo")]
mod ffi {
    extern "Rust" {
        type Item;
        fn check_empty_weak(weak: Weak<Item>) -> bool;
        fn check_shared(
            arc: Arc<Item>,
            weak: Weak<Item>,
            value: i32,
            strong: usize,
            weak_count: usize,
        ) -> bool;
    }

    unsafe extern "C++" {
        include!("demo/arc.hpp");

        fn cpp_observe(arc: Arc<Item>, weak: Weak<Item>, value: i32) -> bool;
        fn cpp_roundtrip_arc(value: Arc<Item>) -> Arc<Item>;
        fn cpp_roundtrip_weak(value: Weak<Item>) -> Weak<Item>;
        fn cpp_moved_weak(value: Weak<Item>) -> Weak<Item>;
        fn cpp_downgrade(value: Arc<Item>) -> Weak<Item>;
        fn cpp_upgrade(value: Weak<Item>) -> Option<Arc<Item>>;
        fn cpp_drop_arc(value: Arc<Item>);
        fn cpp_throw_arc(value: Arc<Item>, weak: Weak<Item>, fail: bool) -> Result<Arc<Item>>;
        fn cpp_roundtrip_option(value: Option<Arc<Item>>) -> Option<Arc<Item>>;
        fn cpp_roundtrip_nested(value: Option<Option<Arc<Item>>>) -> Option<Option<Arc<Item>>>;
    }
}

static DROPS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
struct Item {
    value: i32,
}

impl Drop for Item {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

fn check_shared(
    arc: Arc<Item>,
    weak: Weak<Item>,
    value: i32,
    strong: usize,
    weak_count: usize,
) -> bool {
    arc.value == value
        && Arc::as_ptr(&arc) == weak.as_ptr()
        && Arc::strong_count(&arc) == strong
        && Arc::weak_count(&arc) == weak_count
}

fn check_empty_weak(weak: Weak<Item>) -> bool {
    weak.upgrade().is_none() && weak.weak_count() == 0 && Weak::ptr_eq(&weak, &Weak::new())
}

pub fn exercise() {
    assert!(std::mem::size_of::<Item>() > 0);

    let arc = Arc::new(Item { value: 41 });
    let ptr = Arc::as_ptr(&arc);
    let weak = Arc::downgrade(&arc);
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 1);

    // C++ sends both moved-from Weak handles back to Rust while the owner
    // is live, then checks the surviving handles and their exact counts.
    assert!(ffi::cpp_observe(arc.clone(), weak.clone(), 41));
    assert_eq!(Arc::as_ptr(&arc), ptr);
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 1);
    assert_eq!(DROPS.load(Ordering::SeqCst), 0);

    let returned = ffi::cpp_roundtrip_arc(arc.clone());
    assert_eq!(Arc::as_ptr(&returned), ptr);
    assert_eq!(Arc::strong_count(&arc), 2);
    assert_eq!(Arc::weak_count(&arc), 1);
    drop(returned);
    assert_eq!(Arc::strong_count(&arc), 1);

    let returned_weak = ffi::cpp_roundtrip_weak(weak.clone());
    assert!(Weak::ptr_eq(&weak, &returned_weak));
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 2);
    drop(returned_weak);
    assert_eq!(Arc::weak_count(&arc), 1);

    let from_cpp = ffi::cpp_downgrade(arc.clone());
    assert!(Weak::ptr_eq(&weak, &from_cpp));
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 2);
    assert_eq!(from_cpp.upgrade().as_ref().map(Arc::as_ptr), Some(ptr));
    drop(from_cpp);
    assert_eq!(Arc::weak_count(&arc), 1);

    // Rust's empty Weak has no allocation and stays empty through C++.
    let empty = Weak::<Item>::new();
    assert!(empty.upgrade().is_none());
    assert_eq!(Weak::strong_count(&empty), 0);
    assert_eq!(Weak::weak_count(&empty), 0);
    let empty = ffi::cpp_roundtrip_weak(empty);
    assert!(empty.upgrade().is_none());
    assert_eq!(Weak::strong_count(&empty), 0);
    assert_eq!(Weak::weak_count(&empty), 0);
    assert!(ffi::cpp_upgrade(empty).is_none());
    assert!(check_empty_weak(ffi::cpp_moved_weak(weak.clone())));
    assert_eq!(Arc::weak_count(&arc), 1);

    // A live weak upgrades through C++ while preserving identity and counts.
    let upgraded = ffi::cpp_upgrade(weak.clone()).unwrap();
    assert_eq!(Arc::as_ptr(&upgraded), ptr);
    assert_eq!(Arc::strong_count(&arc), 2);
    assert_eq!(Arc::weak_count(&arc), 1);
    drop(upgraded);
    assert_eq!(Arc::strong_count(&arc), 1);

    assert!(ffi::cpp_roundtrip_option(None).is_none());
    let maybe = ffi::cpp_roundtrip_option(Some(arc.clone()));
    assert_eq!(maybe.as_ref().map(Arc::as_ptr), Some(ptr));
    assert_eq!(Arc::strong_count(&arc), 2);
    assert_eq!(Arc::weak_count(&arc), 1);
    drop(maybe);
    assert_eq!(Arc::strong_count(&arc), 1);

    assert!(ffi::cpp_roundtrip_nested(None).is_none());
    assert!(ffi::cpp_roundtrip_nested(Some(None)).unwrap().is_none());
    let nested = ffi::cpp_roundtrip_nested(Some(Some(arc.clone())))
        .unwrap()
        .unwrap();
    assert_eq!(Arc::as_ptr(&nested), ptr);
    assert_eq!(Arc::strong_count(&arc), 2);
    drop(nested);
    assert_eq!(Arc::strong_count(&arc), 1);

    // A C++ exception unwinds every copied Arc and Weak without dropping Item.
    let error = ffi::cpp_throw_arc(arc.clone(), weak.clone(), true).unwrap_err();
    assert_eq!(error.what(), "arc rejected");
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 1);
    assert_eq!(DROPS.load(Ordering::SeqCst), 0);

    let returned = ffi::cpp_throw_arc(arc.clone(), weak.clone(), false).unwrap();
    assert_eq!(Arc::as_ptr(&returned), ptr);
    assert_eq!(Arc::strong_count(&arc), 2);
    assert_eq!(Arc::weak_count(&arc), 1);
    drop(returned);
    assert_eq!(Arc::strong_count(&arc), 1);

    // Releasing the final strong reference in C++ drops Item once; the weak
    // handle remains valid and upgrades to None until it is released.
    ffi::cpp_drop_arc(arc);
    assert_eq!(DROPS.load(Ordering::SeqCst), 1);
    assert_eq!(Weak::strong_count(&weak), 0);
    assert_eq!(Weak::weak_count(&weak), 0);
    assert!(weak.upgrade().is_none());
    assert!(ffi::cpp_upgrade(weak.clone()).is_none());
    assert_eq!(Weak::weak_count(&weak), 0);
    drop(weak);
    assert_eq!(DROPS.load(Ordering::SeqCst), 1);

    // The same expiry path when Rust releases the last strong reference.
    let expired = Arc::new(Item { value: 7 });
    let expired_weak = Arc::downgrade(&expired);
    drop(expired);
    assert_eq!(DROPS.load(Ordering::SeqCst), 2);
    assert_eq!(Weak::strong_count(&expired_weak), 0);
    assert!(expired_weak.upgrade().is_none());
    assert!(ffi::cpp_upgrade(expired_weak.clone()).is_none());
    assert_eq!(Weak::weak_count(&expired_weak), 0);
    drop(expired_weak);
    assert_eq!(DROPS.load(Ordering::SeqCst), 2);
}
