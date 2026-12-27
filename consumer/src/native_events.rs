//! Borrow stack captures for synchronous delivery. Retained callbacks share
//! an Arc. Native functions stay opaque and are copied explicitly.
use cxx::{CxxMut, CxxRef};
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

#[cxx::bridge(namespace = "scoped")]
mod ffi {
    extern "Rust" {
        type Hooks<'env>;
        fn on_read(h: &Hooks<'_>, e: CxxRef<Event>);
        fn on_write(h: &Hooks<'_>, e: CxxMut<Event>) -> Result<()>;
        fn on_pair(h: &Hooks<'_>, c: CxxMut<Context>, e: CxxMut<Event>);

        type Listener;
        fn on_notify(listener: Arc<Listener>, slot: &Subscription, n: u32) -> Result<u32>;
        type Probe;
    }
    unsafe extern "C++" {
        include!("demo/native_events.hpp");
        type Event;
        type Context;
        fn count(self: CxxRef<Event>) -> i32;
        fn bump(self: CxxMut<Event>);
        fn reenter(self: CxxMut<Event>) -> Result<()>;
        fn record(self: CxxMut<Context>, e: CxxRef<Event>);
        // Neither function retains the hooks or calls them from other threads.
        fn deliver(h: &Hooks<'_>, first: fn(CxxMut<Event>), fail: bool) -> Result<i32>;
        fn invoke_expired(h: &Hooks<'_>) -> Result<()>;
        fn invoke_wrong_thread() -> Result<i32>;

        type Subscription;
        fn subscribe(listener: Arc<Listener>, fail: bool) -> Result<UniquePtr<Subscription>>;
        fn notify(self: &Subscription, n: u32) -> Result<u32>;
        fn notify_copy(self: &Subscription, n: u32) -> Result<u32>;
        fn cancel(self: &Subscription);
        fn notify_and_release(slot: UniquePtr<Subscription>, n: u32) -> Result<u32>;

        type NativeFunction;
        fn native_counter(probe: Arc<Probe>, fail_copy: bool) -> Result<UniquePtr<NativeFunction>>;
        fn empty_function() -> Result<UniquePtr<NativeFunction>>;
        fn move_function(
            source: UniquePtr<NativeFunction>,
            destination: UniquePtr<NativeFunction>,
        ) -> Result<UniquePtr<NativeFunction>>;
        fn has_value(self: &NativeFunction) -> bool;
        fn call(self: &NativeFunction, step: u32) -> Result<u32>;
        fn try_clone(self: &NativeFunction) -> Result<UniquePtr<NativeFunction>>;
    }
}

type WriteResult = Result<(), Box<dyn std::error::Error>>;

// Each event and context gets a fresh borrow, independent of the captures.
struct Hooks<'env> {
    read: &'env dyn for<'a> Fn(CxxRef<'a, ffi::Event>),
    write: &'env dyn for<'a> Fn(CxxMut<'a, ffi::Event>) -> WriteResult,
    pair: &'env dyn for<'a, 'b> Fn(CxxMut<'a, ffi::Context>, CxxMut<'b, ffi::Event>),
}
fn on_read(h: &Hooks<'_>, e: CxxRef<'_, ffi::Event>) {
    (h.read)(e);
}
fn on_write(h: &Hooks<'_>, e: CxxMut<'_, ffi::Event>) -> WriteResult {
    (h.write)(e)
}
fn on_pair(h: &Hooks<'_>, c: CxxMut<'_, ffi::Context>, e: CxxMut<'_, ffi::Event>) {
    (h.pair)(c, e);
}

type Notify = dyn Fn(&ffi::Subscription, u32) -> Result<u32, &'static str> + Send + Sync + 'static;
struct Listener(Box<Notify>);

fn on_notify(
    listener: Arc<Listener>,
    slot: &ffi::Subscription,
    n: u32,
) -> Result<u32, &'static str> {
    (listener.0)(slot, n)
}

struct Probe(Arc<AtomicUsize>);

impl Drop for Probe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn exercise_borrowed() {
    assert_eq!(
        ffi::invoke_wrong_thread().unwrap_err().what(),
        "callback on wrong thread"
    );
    enum Failure {
        None,
        Nested,
        After,
    }
    for failure in [Failure::None, Failure::Nested, Failure::After] {
        let trace = RefCell::new(Vec::new());
        let h = Hooks {
            read: &|e| trace.borrow_mut().push(ffi::count(e)),
            write: &|e| {
                let n = ffi::count(e.into());
                // End the RefCell borrow before reentering the same closure.
                trace.borrow_mut().push(n);
                if n == 2 && matches!(failure, Failure::Nested) {
                    return Err("nested write failed".into());
                }
                ffi::bump(e);
                if n == 1 {
                    ffi::reenter(e)?;
                }
                trace.borrow_mut().push(ffi::count(e.into()));
                Ok(())
            },
            pair: &|c, e| ffi::record(c, e.into()),
        };
        let result = ffi::deliver(&h, ffi::bump, matches!(failure, Failure::After));
        match failure {
            Failure::None => assert_eq!(result.unwrap(), 3),
            Failure::Nested => assert_eq!(result.unwrap_err().what(), "nested write failed"),
            Failure::After => assert_eq!(result.unwrap_err().what(), "after delivery"),
        }
        assert_eq!(
            ffi::invoke_expired(&h).unwrap_err().what(),
            "expired callback"
        );
        if matches!(failure, Failure::Nested) {
            assert_eq!(trace.into_inner(), [1, 2]);
        } else {
            assert_eq!(trace.into_inner(), [1, 2, 3, 3, 3]);
        }
    }
}

fn exercise_retained() {
    let drops = Arc::new(AtomicUsize::new(0));
    let probe = Probe(drops.clone());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let origin = thread::current().id();
    let listener = Arc::new(Listener(Box::new(move |slot, depth| {
        let _keep = &probe;
        seen.lock().unwrap().push(thread::current().id());
        if depth == 0 {
            slot.cancel();
            return Ok(0);
        }
        let nested = slot.notify(depth - 1).map_err(|_| "nested call failed")?;
        Ok(nested + 1)
    })));
    let weak = Arc::downgrade(&listener);
    let slot = ffi::subscribe(listener, false).unwrap();
    assert_eq!(weak.strong_count(), 1);
    // The worker cancels its own copy. The original slot remains usable.
    assert_eq!(slot.notify_copy(2).unwrap(), 2);
    assert_eq!(weak.strong_count(), 1);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    assert_eq!(slot.notify(1).unwrap(), 1);
    let calls = Arc::try_unwrap(calls).unwrap().into_inner().unwrap();
    let worker = calls[0];
    assert_ne!(worker, origin);
    assert_eq!(calls, [worker, worker, worker, origin, origin]);
    assert_eq!(slot.notify(1).unwrap_err().what(), "cancelled");
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(slot);
    assert_eq!(drops.load(Ordering::Relaxed), 1);

    for fail in [false, true] {
        let drops = Arc::new(AtomicUsize::new(0));
        let probe = Probe(drops.clone());
        let listener = Arc::new(Listener(Box::new(move |_, _| {
            let _keep = &probe;
            Err("listener error")
        })));
        let result = ffi::subscribe(listener, fail);
        if fail {
            assert_eq!(result.err().unwrap().what(), "subscription failed");
        } else {
            let slot = result.unwrap();
            assert_eq!(slot.notify_copy(1).unwrap_err().what(), "listener error");
            assert_eq!(slot.notify(1).unwrap_err().what(), "listener error");
            assert_eq!(drops.load(Ordering::Relaxed), 0);
        }
        assert_eq!(drops.load(Ordering::Relaxed), 1);
    }
}

fn exercise_worker_drop() {
    use std::sync::mpsc;

    struct WorkerProbe(mpsc::Sender<(&'static str, thread::ThreadId)>);
    impl WorkerProbe {
        fn record(&self, event: &'static str) {
            let _ = self.0.send((event, thread::current().id()));
        }
    }
    impl Drop for WorkerProbe {
        fn drop(&mut self) {
            self.record("drop");
        }
    }

    for fail in [false, true] {
        let (sender, events) = mpsc::channel();
        let probe = WorkerProbe(sender);
        let listener = Arc::new(Listener(Box::new(move |_, n| {
            probe.record("invoke");
            if fail { Err("worker error") } else { Ok(n) }
        })));
        let weak = Arc::downgrade(&listener);
        let slot = ffi::subscribe(listener, false).unwrap();
        assert_eq!(weak.strong_count(), 1);
        let result = ffi::notify_and_release(slot, 42);
        if fail {
            assert_eq!(result.unwrap_err().what(), "worker error");
        } else {
            assert_eq!(result.unwrap(), 42);
        }
        assert!(weak.upgrade().is_none());
        let trace: Vec<_> = events.try_iter().collect();
        assert_eq!(trace.len(), 2);
        let worker = trace[0].1;
        assert_ne!(worker, thread::current().id());
        assert_eq!(trace, [("invoke", worker), ("drop", worker)]);
    }
}

fn exercise_native() {
    let empty = ffi::empty_function().unwrap();
    assert!(!empty.has_value());
    assert_eq!(empty.call(1).unwrap_err().what(), "empty function");
    assert_eq!(empty.try_clone().err().unwrap().what(), "empty function");

    for fail_copy in [false, true] {
        let drops = Arc::new(AtomicUsize::new(0));
        let probe = Arc::new(Probe(drops.clone()));
        let weak = Arc::downgrade(&probe);
        let original = ffi::native_counter(probe, fail_copy).unwrap();
        assert!(original.has_value());
        assert_eq!(original.call(5).unwrap(), 5);

        // Move a live counter twice, even when copying its target would throw.
        let replaced = Arc::new(AtomicUsize::new(0));
        let destination = ffi::native_counter(Arc::new(Probe(replaced.clone())), true).unwrap();
        assert_eq!(replaced.load(Ordering::Relaxed), 0);
        let original = ffi::move_function(original, destination).unwrap();
        assert_eq!(replaced.load(Ordering::Relaxed), 1);
        assert_eq!(weak.strong_count(), 1);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        assert_eq!(original.call(0).unwrap_err().what(), "zero step");
        let result = original.try_clone();
        if fail_copy {
            assert_eq!(result.err().unwrap().what(), "counter copy failed");
            assert_eq!(weak.strong_count(), 1);
            assert_eq!(original.call(1).unwrap(), 6);
            drop(original);
        } else {
            let copy = result.unwrap();
            // Each std::function has its own counter and shares the probe.
            assert_eq!(weak.strong_count(), 2);
            assert_eq!(original.call(1).unwrap(), 6);
            drop(original);
            assert_eq!(weak.strong_count(), 1);
            assert_eq!(drops.load(Ordering::Relaxed), 0);
            assert_eq!(copy.call(2).unwrap(), 7);
            drop(copy);
        }
        assert!(weak.upgrade().is_none());
        assert_eq!(drops.load(Ordering::Relaxed), 1);
    }
}

pub fn exercise() {
    exercise_borrowed();
    exercise_retained();
    exercise_worker_drop();
    exercise_native();
}
