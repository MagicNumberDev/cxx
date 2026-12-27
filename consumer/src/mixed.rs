use crate::optional::ffi::{node_drops, optional_node_live};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static PROBE_LIVE: AtomicUsize = AtomicUsize::new(0);
static PROBE_DROPS: AtomicUsize = AtomicUsize::new(0);
static NEXT_PROBE_ID: AtomicU64 = AtomicU64::new(1);

#[cxx::bridge(namespace = "mixed")]
#[cxx_alias(Items = CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>)]
#[cxx_alias(OwnedItems = UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>)]
mod ffi {
    extern "Rust" {
        type Probe;

        fn probe_id(probe: &Probe) -> u64;
        fn rust_roundtrip(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
        fn rust_throw(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
    }

    unsafe extern "C++" {
        include!("demo/mixed.hpp");

        #[namespace = "demo"]
        type OptionalNode = crate::templates::ffi::OptionalNode;

        fn consume_err(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<u64>;
        fn make_ok(
            first: i64,
            last: i64,
        ) -> Result<
            UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
            Box<Probe>,
        >;
        fn make_err(
            probe: Box<Probe>,
        ) -> Result<
            UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
            Box<Probe>,
        >;
        fn roundtrip(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
        fn reenter_borrowed(
            values: &CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>,
            text: &CxxString,
            node: &OptionalNode,
        ) -> bool;
        fn reenter(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
        fn throw_before(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
        fn throw_after(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
        fn call_rust_throw(
            value: Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        ) -> Result<
            Result<
                UniquePtr<CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>>>,
                Box<Probe>,
            >,
        >;
    }

    impl CxxDeque<CxxVariant<i64, CxxString, CxxOptional<OptionalNode>>> {}
}

use ffi::{Items, OwnedItems};
type Business = Result<OwnedItems, Box<Probe>>;

#[derive(Debug)]
struct Probe {
    id: u64,
}

impl Probe {
    fn new() -> Self {
        let id = NEXT_PROBE_ID.fetch_add(1, Ordering::SeqCst);
        PROBE_LIVE.fetch_add(1, Ordering::SeqCst);
        Probe { id }
    }

    fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        PROBE_LIVE.fetch_sub(1, Ordering::SeqCst);
        PROBE_DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

fn probe_id(probe: &Probe) -> u64 {
    probe.id()
}

fn inspect_items(items: &Items) -> (i64, i64) {
    // Reuse the OptionalNode projection owned by the templates bridge.
    // Neither the engaged nor the empty slot needs a mutable projection.
    let live = optional_node_live();
    let drops = node_drops();
    assert_eq!(items.len(), 5);
    assert!(!items.is_empty());
    let full = items.get(3).unwrap().get::<2, _>().unwrap();
    let node = full.as_ref().unwrap();
    assert_eq!(node.id(), 53);
    let empty = items.get(4).unwrap().get::<2, _>().unwrap();
    assert!(empty.as_ref().is_none());
    assert!(items.get(5).is_none());
    assert!(items.get(usize::MAX).is_none());

    let first = items.get(0).expect("first variant");
    assert_eq!(first.index(), Some(0));
    assert!(first.get::<1, _>().is_none());
    let first_value = *first.get::<0, _>().expect("first i64");

    let middle = items.get(1).expect("middle variant");
    assert_eq!(middle.index(), Some(1));
    assert!(middle.get::<0, _>().is_none());
    assert_eq!(
        middle.get::<1, _>().expect("middle string").as_bytes(),
        b"a\0b"
    );

    let last = items.get(2).expect("last variant");
    assert_eq!(last.index(), Some(0));
    assert!(last.get::<1, _>().is_none());
    let last_value = *last.get::<0, _>().expect("last i64");

    // C++ is still iterating the deque. Reenter C++ through get while the
    // callback holds a borrow, then read the original element again.
    let mut indices = Vec::new();
    items.for_each(|item| {
        let index = indices.len();
        let before = item.index();
        let again = items.get(index).expect("reentrant projection");
        assert!(std::ptr::eq(item, again));
        if index == 1 {
            let text = item.get::<1, _>().unwrap();
            let bytes = text.as_bytes();
            assert!(ffi::reenter_borrowed(items, text, node));
            assert_eq!(bytes, b"a\0b");
            assert!(std::ptr::eq(bytes, text.as_bytes()));
        }
        assert_eq!(item.index(), before);
        indices.push(before);
    });
    assert_eq!(indices, [Some(0), Some(1), Some(0), Some(2), Some(2)]);
    let again = items.get(3).unwrap().get::<2, _>().unwrap();
    assert!(std::ptr::eq(full, again));
    assert!(std::ptr::eq(node, again.as_ref().unwrap()));
    assert_eq!(node.id(), 53);
    assert!(empty.is_none());
    assert_eq!(optional_node_live(), live);
    assert_eq!(node_drops(), drops);
    (first_value, last_value)
}

fn rust_roundtrip(value: Business) -> Result<Business, &'static str> {
    let live = PROBE_LIVE.load(Ordering::SeqCst);
    let drops = PROBE_DROPS.load(Ordering::SeqCst);
    match value {
        Ok(items) => {
            let address = items.as_ptr() as usize;
            let expected = inspect_items(&items);
            let nested = ffi::reenter(Ok(items)).expect("C++ reentry threw");
            let items = match nested {
                Ok(items) => items,
                Err(_) => panic!("C++ reentry changed ok to err"),
            };
            assert_eq!(items.as_ptr() as usize, address);
            assert_eq!(inspect_items(&items), expected);
            Ok(Ok(items))
        }
        Err(probe) => {
            let id = probe.id();
            let address = std::ptr::from_ref(&*probe) as usize;
            let nested = ffi::reenter(Err(probe)).expect("C++ reentry threw");
            let probe = match nested {
                Err(probe) => probe,
                Ok(_) => panic!("C++ reentry changed err to ok"),
            };
            assert_eq!(probe.id(), id);
            assert_eq!(std::ptr::from_ref(&*probe) as usize, address);
            Ok(Err(probe))
        }
    }
    .inspect(|_| {
        assert_eq!(PROBE_LIVE.load(Ordering::SeqCst), live);
        assert_eq!(PROBE_DROPS.load(Ordering::SeqCst), drops);
    })
}

fn rust_throw(value: Business) -> Result<Business, &'static str> {
    match &value {
        Ok(items) => {
            let _ = inspect_items(items);
        }
        Err(probe) => {
            assert_ne!(probe.id(), 0);
        }
    }
    drop(value);
    Err("mixed rust threw")
}

fn outer_exception<T>(result: Result<T, cxx::Exception>) -> cxx::Exception {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected outer C++ exception"),
    }
}

// Check each path independently. Each C++ preserve call also destroys one
// temporary deque when move-assigning over the initial Ok payload.
#[track_caller]
fn assert_cleanup(rust_drops: usize, native_drops: usize, run: impl FnOnce()) {
    let live = PROBE_LIVE.load(Ordering::SeqCst);
    let drops = PROBE_DROPS.load(Ordering::SeqCst);
    let native_live = optional_node_live();
    let destroyed = node_drops();
    run();
    assert_eq!(PROBE_LIVE.load(Ordering::SeqCst), live);
    assert_eq!(PROBE_DROPS.load(Ordering::SeqCst), drops + rust_drops);
    assert_eq!(optional_node_live(), native_live);
    assert_eq!(node_drops(), destroyed + native_drops);
}

fn exercise_ownership() {
    // C++ constructs the Ok payload. Rust releases it via UniquePtr::drop.
    assert_cleanup(0, 1, || {
        let items = ffi::make_ok(11, 29).unwrap();
        assert_eq!(optional_node_live(), 1);
        assert_eq!(inspect_items(&items), (11, 29));
        drop(items);
    });

    // C++ consumes the Rust allocation and returns only its id. Its local
    // rust::Result releases the Box on normal return.
    assert_cleanup(1, 0, || {
        let probe = Box::new(Probe::new());
        let id = probe.id();
        assert_eq!(PROBE_LIVE.load(Ordering::SeqCst), 1);
        assert_eq!(ffi::consume_err(Err(probe)).unwrap(), id);
    });

    // Constructing an Err in C++ and handing it back keeps the Box alive.
    assert_cleanup(1, 0, || {
        let probe = Box::new(Probe::new());
        let address = std::ptr::from_ref(&*probe);
        let id = probe.id();
        let returned = ffi::make_err(probe).err().expect("make_err returned ok");
        assert_eq!(returned.id(), id);
        assert_eq!(std::ptr::from_ref(&*returned), address);
        assert_eq!(PROBE_LIVE.load(Ordering::SeqCst), 1);
        drop(returned);
    });
}

fn exercise_roundtrip() {
    // Rust -> C++ -> Rust -> C++ -> Rust. Both roundtrip and reenter call
    // preserve, so two temporary deques are gone before the final drop.
    assert_cleanup(0, 3, || {
        let items = ffi::make_ok(-7, 42).unwrap();
        let address = items.as_ptr();
        let returned = ffi::roundtrip(Ok(items)).unwrap().unwrap();
        assert_eq!(returned.as_ptr(), address);
        assert_eq!(inspect_items(&returned), (-7, 42));
        assert_eq!(optional_node_live(), 1);
        drop(returned);
    });
    assert_cleanup(1, 2, || {
        let probe = Box::new(Probe::new());
        let address = std::ptr::from_ref(&*probe);
        let id = probe.id();
        let returned = ffi::roundtrip(Err(probe)).unwrap().err().expect("lost Err");
        assert_eq!(returned.id(), id);
        assert_eq!(std::ptr::from_ref(&*returned), address);
        assert_eq!(PROBE_LIVE.load(Ordering::SeqCst), 1);
        drop(returned);
    });
}

fn exercise_rollback() {
    // The outer error must survive either business branch. Only throw_after
    // reenters Rust and goes through preserve before unwinding.
    type Throw = fn(Business) -> Result<Business, cxx::Exception>;
    let cases: [(Throw, &str, usize); 3] = [
        (ffi::throw_before, "mixed c++ threw before", 0),
        (ffi::throw_after, "mixed c++ threw after", 1),
        (ffi::call_rust_throw, "mixed rust threw", 0),
    ];
    for (throw, message, temporaries) in cases {
        assert_cleanup(1, temporaries, || {
            let error = outer_exception(throw(Err(Box::new(Probe::new()))));
            assert_eq!(error.what(), message);
        });
        assert_cleanup(0, temporaries + 1, || {
            let items = ffi::make_ok(71, 72).unwrap();
            let error = outer_exception(throw(Ok(items)));
            assert_eq!(error.what(), message);
        });
    }
}

pub fn exercise() {
    exercise_ownership();
    exercise_roundtrip();
    exercise_rollback();
}
