//! Scoped events expose two binary views. Only owned snapshots may escape.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

type EventRef<'a> = &'a ffi::Event;
struct Listener(Box<dyn for<'a> Fn(EventRef<'a>) + Send + Sync>);

fn dispatch(listener: &Listener, event: EventRef<'_>) {
    (listener.0)(event);
}

#[cxx::bridge(namespace = "demo")]
mod ffi {
    extern "Rust" {
        type Listener;
        fn dispatch(listener: &Listener, event: &Event);
    }
    unsafe extern "C++" {
        include!("demo/events.hpp");
        type Event;
        fn first(self: &Event) -> &[u8];
        fn second(self: &Event) -> &[u8];
        fn nested(self: &Event) -> Result<bool>;
        fn unsubscribe(self: &Event);
        fn deliver(listener: Box<Listener>, first: &[u8], second: &[u8]) -> Result<()>;
    }
}

pub fn exercise() {
    for size in [0, 3, 4096].into_iter().cycle().take(300) {
        let mut source = vec![0xff; size];
        let saved = Arc::new(std::sync::Mutex::new(Vec::new()));
        let snapshots = saved.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let listener = Listener(Box::new(move |event| {
            let index = count.fetch_add(1, Ordering::SeqCst);
            let first = event.first();
            let second = event.second();
            if index == 0 {
                assert!(event.nested().unwrap());
                assert!(!event.nested().unwrap());
            } else {
                event.unsubscribe();
            }
            // Both views survive reentry and removal of the registered copy.
            snapshots
                .lock()
                .unwrap()
                .push((first.to_vec(), second.to_vec()));
        }));
        ffi::deliver(Box::new(listener), &source, b"a\0b").unwrap();
        source.fill(0);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(Arc::strong_count(&calls), 1);
        assert_eq!(
            *saved.lock().unwrap(),
            vec![(vec![0xff; size], b"a\0b".to_vec()); 2]
        );
    }
}
