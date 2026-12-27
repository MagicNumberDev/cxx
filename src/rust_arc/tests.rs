use super::{RustArc, operations};
use alloc::sync::{Arc, Weak};
use core::marker::PhantomData;
use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

struct DropCounter {
    drops: Arc<AtomicUsize>,
}

impl DropCounter {
    fn new(drops: &Arc<AtomicUsize>) -> Self {
        Self {
            drops: drops.clone(),
        }
    }
}

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

fn drop_count(drops: &Arc<AtomicUsize>) -> usize {
    drops.load(Ordering::SeqCst)
}

#[test]
fn operations_table_handles_clone_downgrade_upgrade_and_drop() {
    let drops = Arc::new(AtomicUsize::new(0));
    let carrier = RustArc::from_arc(Arc::new(DropCounter::new(&drops)));
    let ops = carrier.ops;

    // SAFETY: ptr is a live strong pointer produced by from_arc. The clone is
    // immediately balanced by drop_arc.
    unsafe {
        (ops.clone_arc)(carrier.ptr);
        (ops.drop_arc)(carrier.ptr);
    }
    assert_eq!(drop_count(&drops), 0);

    // SAFETY: ptr remains live. downgrade returns one owned weak pointer,
    // clone_weak returns a second, and upgrade returns a new owned strong
    // pointer while carrier still keeps the strong count nonzero.
    let weak = unsafe { (ops.downgrade)(carrier.ptr) };
    let weak_clone = unsafe { (ops.clone_weak)(weak) };
    let upgraded = unsafe { (ops.upgrade)(weak_clone) };
    assert!(!upgraded.is_null());

    // SAFETY: upgraded is the owned strong pointer returned above.
    unsafe { (ops.drop_arc)(upgraded) };
    assert_eq!(drop_count(&drops), 0);

    // SAFETY: weak_clone is the owned weak pointer returned by clone_weak.
    unsafe { (ops.drop_weak)(weak_clone) };
    assert_eq!(drop_count(&drops), 0);

    drop(carrier);
    assert_eq!(drop_count(&drops), 1);

    // SAFETY: weak is still an owned weak pointer. The final strong count is
    // gone, so upgrade must return null; drop_weak releases weak itself.
    assert!(unsafe { (ops.upgrade)(weak) }.is_null());
    unsafe { (ops.drop_weak)(weak) };
    assert_eq!(drop_count(&drops), 1);
}

#[test]
fn arc_round_trip_drops_payload_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let arc = RustArc::from_arc(Arc::new(DropCounter::new(&drops))).into_arc();
    assert_eq!(Arc::strong_count(&arc), 1);
    assert_eq!(drop_count(&drops), 0);
    drop(arc);
    assert_eq!(drop_count(&drops), 1);
}

#[test]
fn weak_new_round_trips_as_empty_and_drops() {
    let carrier = RustArc::<u8, true>::from_weak(Weak::<u8>::new());
    let weak = carrier.into_weak();
    assert!(weak.upgrade().is_none());
    drop(weak);

    let carrier = RustArc::<u8, true>::from_weak(Weak::<u8>::new());
    drop(carrier);
}

#[test]
fn weak_upgrade_is_empty_after_last_strong_is_dropped() {
    let drops = Arc::new(AtomicUsize::new(0));
    let strong = Arc::new(DropCounter::new(&drops));
    let carrier = RustArc::<DropCounter, true>::from_weak(Arc::downgrade(&strong));
    let weak = carrier.into_weak();

    assert!(weak.upgrade().is_some());
    assert_eq!(drop_count(&drops), 0);
    drop(strong);
    assert_eq!(drop_count(&drops), 1);
    assert!(weak.upgrade().is_none());
}

#[test]
#[should_panic(expected = "moved-from rust::Arc")]
fn into_arc_rejects_moved_from_null_handle() {
    let carrier = RustArc::<u8, false> {
        ptr: ptr::null(),
        ops: operations::<u8>(),
        target: PhantomData,
    };
    let _ = carrier.into_arc();
}

#[test]
fn moved_from_null_handle_becomes_empty_weak() {
    let carrier = RustArc::<u8, true> {
        ptr: ptr::null(),
        ops: operations::<u8>(),
        target: PhantomData,
    };
    let weak = carrier.into_weak();
    assert!(weak.upgrade().is_none());
    assert_eq!(weak.weak_count(), 0);
    assert!(Weak::ptr_eq(&weak, &Weak::new()));
}

#[test]
fn dropping_live_weak_carrier_releases_one_weak_count() {
    let owner = Arc::new(1u8);
    let weak = Arc::downgrade(&owner);
    let carrier = RustArc::from_weak(weak.clone());
    assert_eq!(Arc::weak_count(&owner), 2);

    drop(carrier);
    assert_eq!(Arc::weak_count(&owner), 1);
    assert_eq!(Arc::strong_count(&owner), 1);
}

#[test]
fn dropping_moved_from_null_handles_is_noop() {
    let strong = RustArc::<u8, false> {
        ptr: ptr::null(),
        ops: operations::<u8>(),
        target: PhantomData,
    };
    drop(strong);

    let weak = RustArc::<u8, true> {
        ptr: ptr::null(),
        ops: operations::<u8>(),
        target: PhantomData,
    };
    drop(weak);
}
