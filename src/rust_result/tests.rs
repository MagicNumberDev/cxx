use super::{Payload, RustResult};
use alloc::sync::Arc;
use core::mem::ManuallyDrop;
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
fn unit_success_round_trips_and_is_distinct_from_zero_error() {
    let ok = RustResult::<(), u8>::from_result(Ok(()));
    assert_eq!(ok.tag, 0);
    assert_eq!(ok.into_result(), Ok(()));

    let err = RustResult::<(), u8>::from_result(Err(0));
    assert_eq!(err.tag, 1);
    assert_eq!(err.into_result(), Err(0));
}

#[test]
fn into_result_transfers_ok_and_err_payloads() {
    let ok_drops = Arc::new(AtomicUsize::new(0));
    let ok = RustResult::<_, ()>::from_result(Ok(DropCounter::new(&ok_drops)));
    let ok = ok.into_result().unwrap();
    assert_eq!(drop_count(&ok_drops), 0);
    drop(ok);
    assert_eq!(drop_count(&ok_drops), 1);

    let err_drops = Arc::new(AtomicUsize::new(0));
    let err = RustResult::<(), _>::from_result(Err(DropCounter::new(&err_drops)));
    let err = err.into_result().unwrap_err();
    assert_eq!(drop_count(&err_drops), 0);
    drop(err);
    assert_eq!(drop_count(&err_drops), 1);
}

#[test]
fn dropping_result_runs_payload_destructor_once() {
    let ok_drops = Arc::new(AtomicUsize::new(0));
    let ok = RustResult::<_, ()>::from_result(Ok(DropCounter::new(&ok_drops)));
    drop(ok);
    assert_eq!(drop_count(&ok_drops), 1);

    let err_drops = Arc::new(AtomicUsize::new(0));
    let err = RustResult::<(), _>::from_result(Err(DropCounter::new(&err_drops)));
    drop(err);
    assert_eq!(drop_count(&err_drops), 1);
}

#[test]
#[should_panic(expected = "moved-from rust::Result")]
fn into_result_rejects_invalid_tag() {
    let result = RustResult::<u8, u8> {
        payload: Payload {
            ok: ManuallyDrop::new(0),
        },
        tag: 2,
    };
    let _ = result.into_result();
}
