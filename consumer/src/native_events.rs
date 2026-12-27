//! Call-scoped credentials can alias during synchronous reentry. Only
//! copied integers and an owned Rust capture survive event delivery.
use cxx::{CxxMut, CxxRef};
use std::cell::RefCell;
use std::rc::Rc;

#[cxx::bridge(namespace = "scoped")]
mod ffi {
    extern "Rust" {
        type Hooks;
        fn on_read(h: &Hooks, e: CxxRef<Event>);
        fn on_write(h: &Hooks, e: CxxMut<Event>);
        fn on_pair(h: &Hooks, c: CxxMut<Context>, e: CxxMut<Event>);
    }
    unsafe extern "C++" {
        include!("demo/native_events.hpp");
        type Event;
        type Context;
        fn count(self: CxxRef<Event>) -> i32;
        fn bump(self: CxxMut<Event>);
        fn reenter(self: CxxMut<Event>) -> Result<()>;
        fn record(self: CxxMut<Context>, e: CxxRef<Event>);
        fn deliver(h: Box<Hooks>, first: fn(CxxMut<Event>), fail: bool) -> Result<i32>;
    }
}

type Pair = dyn for<'a, 'b> Fn(CxxMut<'a, ffi::Context>, CxxMut<'b, ffi::Event>);
struct Hooks {
    read: Box<dyn for<'a> Fn(CxxRef<'a, ffi::Event>)>,
    write: Box<dyn for<'a> Fn(CxxMut<'a, ffi::Event>)>,
    pair: Box<Pair>,
}
fn on_read(h: &Hooks, e: CxxRef<'_, ffi::Event>) {
    (h.read)(e);
}
fn on_write(h: &Hooks, e: CxxMut<'_, ffi::Event>) {
    (h.write)(e);
}
fn on_pair(h: &Hooks, c: CxxMut<'_, ffi::Context>, e: CxxMut<'_, ffi::Event>) {
    (h.pair)(c, e);
}

pub fn exercise() {
    for fail in [false, true] {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let read = trace.clone();
        let write = trace.clone();
        let h = Hooks {
            read: Box::new(move |e| read.borrow_mut().push(ffi::count(e))),
            write: Box::new(move |e| {
                let n = ffi::count(e.into());
                // End the RefCell borrow before reentering the same closure.
                write.borrow_mut().push(n);
                ffi::bump(e);
                if n == 1 {
                    ffi::reenter(e).unwrap();
                }
                write.borrow_mut().push(ffi::count(e.into()));
            }),
            pair: Box::new(|c, e| ffi::record(c, e.into())),
        };
        let result = ffi::deliver(Box::new(h), ffi::bump, fail);
        if fail {
            assert_eq!(result.unwrap_err().what(), "after delivery");
        } else {
            assert_eq!(result.unwrap(), 3);
        }
        assert_eq!(*trace.borrow(), [1, 2, 3, 3, 3]);
        assert_eq!(Rc::strong_count(&trace), 1);
    }
}
