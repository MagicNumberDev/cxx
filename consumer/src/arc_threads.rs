use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

#[cxx::bridge(namespace = "arc_threads")]
mod ffi {
    extern "Rust" {
        type Payload;
        fn check_thread(arc: Arc<Payload>, weak: Weak<Payload>) -> bool;
    }

    unsafe extern "C++" {
        include!("demo/arc_threads.hpp");

        fn cpp_threads(
            arc: Arc<Payload>,
            weak: Weak<Payload>,
            threads: usize,
            iterations: usize,
        ) -> Result<usize>;
    }
}

const VALUE: u64 = 0xfeed_face_cafe_beef;

struct Payload {
    value: u64,
    drops: Arc<AtomicUsize>,
}

impl Drop for Payload {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

fn check_thread(arc: Arc<Payload>, weak: Weak<Payload>) -> bool {
    // Other workers can change both counts while this callback runs.
    arc.value == VALUE
        && Arc::strong_count(&arc) >= 2
        && Arc::weak_count(&arc) >= 2
        && weak.upgrade().is_some_and(|up| Arc::ptr_eq(&arc, &up))
}

pub fn exercise() {
    const THREADS: usize = 8;
    const ITERATIONS: usize = 1_000;

    let drops = Arc::new(AtomicUsize::new(0));
    let arc = Arc::new(Payload {
        value: VALUE,
        drops: drops.clone(),
    });
    let weak = Arc::downgrade(&arc);
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 1);

    let checked = ffi::cpp_threads(arc.clone(), weak.clone(), THREADS, ITERATIONS).unwrap();
    assert_eq!(checked, THREADS * ITERATIONS);
    assert_eq!(Arc::as_ptr(&arc), weak.as_ptr());
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(Arc::weak_count(&arc), 1);
    assert_eq!(drops.load(Ordering::Relaxed), 0);

    drop(arc);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    assert_eq!(Weak::strong_count(&weak), 0);
    assert_eq!(Weak::weak_count(&weak), 0);
    assert!(weak.upgrade().is_none());
    drop(weak);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}
