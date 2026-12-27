//! Runs the same scenario through the handwritten bridge and through the
//! extension, and checks that they behave alike.

mod arc;
mod arc_threads;
mod collections;
mod composition;
mod container_codec;
mod events;
mod manual;
mod mixed;
mod mutation;
mod native_events;
mod open_codec;
mod optional;
mod outcome;
mod references;
mod reuse;
mod sequences;
mod templates;
mod text;
mod values;
mod window;

// The bound is what lets a `UniquePtr<Handle>` to an opaque type be dereferenced,
// pinned and released.
fn exercise<Handle: cxx::memory::UniquePtrTarget>(
    handle_id: fn(&Handle) -> usize,
    handle_reset: fn(std::pin::Pin<&mut Handle>, usize),
    make_handle: fn(usize) -> cxx::UniquePtr<Handle>,
    release_handle: fn(cxx::UniquePtr<Handle>) -> usize,
) {
    let mut handle = make_handle(1);
    assert_eq!(1, handle_id(&handle));
    handle_reset(handle.pin_mut(), 2);
    assert_eq!(2, handle_id(&handle));
    // Ownership moves into C++.
    assert_eq!(2, release_handle(handle));
}

fn exercise_scoped_codecs() {
    use templates::ffi::{make_owner, owner_destroyed, owner_live, scoped_pair, take_scoped_trace};

    let before = owner_destroyed();
    templates::ffi::check_owner_moves().unwrap();
    assert_eq!(owner_destroyed() - before, 2);

    // P, V, T, L mark prepare, view, target and lower. Only constructed
    // storage is destroyed, in reverse order. No failure skips the tail.
    assert_eq!(owner_live(), 0);
    for (first, second, message, trace) in [
        (-1, 20, "prepare failed", "P"),
        (10, -1, "prepare failed", "PP1"),
        (-2, 20, "view failed", "PPV21"),
        (10, -2, "view failed", "PPVV21"),
        (10, -3, "target failed", "PPVVT21"),
        (10, -4, "lower failed", "PPVVTL21"),
    ] {
        let before = owner_destroyed();
        let err = scoped_pair(make_owner(first), make_owner(second), make_owner(30))
            .err()
            .unwrap();
        assert_eq!(err.what(), message);
        assert_eq!(take_scoped_trace(), trace);
        assert_eq!(owner_destroyed() - before, 3);
        assert_eq!(owner_live(), 0);
    }

    let before = owner_destroyed();
    let independent = scoped_pair(make_owner(10), make_owner(20), make_owner(30)).unwrap();
    assert_eq!(take_scoped_trace(), "PPVVTL21");
    assert_eq!(owner_destroyed() - before, 3);
    assert_eq!(owner_live(), 1);
    assert_eq!(independent.id(), 20);
    drop(independent);
    assert_eq!(owner_destroyed() - before, 4);
    assert_eq!(owner_live(), 0);

    // Two nested calls release slots 4 and 3 before the outer lower runs.
    let before = owner_destroyed();
    let outer = scoped_pair(make_owner(10), make_owner(21), make_owner(30)).unwrap();
    assert_eq!(take_scoped_trace(), "PPVVTPPVVTL43PPVVTL43L21");
    assert_eq!(outer.id(), 21);
    assert_eq!(owner_live(), 1);
    assert_eq!(owner_destroyed() - before, 10);
    drop(outer);
    assert_eq!(owner_destroyed() - before, 11);
    assert_eq!(owner_live(), 0);
}

fn exercise_scoped_threads() {
    use templates::ffi::{make_owner, owner_destroyed, owner_live, scoped_pair, take_scoped_trace};

    // Keep every worker's result and unread trace alive at the same time.
    let ids = [40, 41, 42, 43];
    let ready = std::sync::Barrier::new(ids.len());
    let calls = templates::ffi::owner_target_calls();
    let before = owner_destroyed();
    std::thread::scope(|scope| {
        for id in ids {
            let ready = &ready;
            scope.spawn(move || {
                let result = scoped_pair(make_owner(10), make_owner(id), make_owner(30));
                ready.wait();
                let owner = result.unwrap();
                assert_eq!(owner.id(), id);
                assert_eq!(owner_live(), 1);
                assert_eq!(owner_destroyed(), 3);
                assert_eq!(take_scoped_trace(), "PPVVTL21");
                drop(owner);
                assert_eq!(owner_destroyed(), 4);
                assert_eq!(templates::ffi::owner_target_calls(), 0);
                let err = templates::ffi::observe_codec_throws(make_owner(id)).unwrap_err();
                assert_eq!(err.what(), "owner target threw");
                assert_eq!(templates::ffi::owner_target_calls(), 1);
                assert_eq!(owner_destroyed(), 5);
                assert_eq!(owner_live(), 0);
                for _ in 0..16 {
                    exercise_scoped_codecs();
                }
            });
        }
    });
    assert_eq!(owner_live(), 0);
    assert_eq!(owner_destroyed(), before);
    assert_eq!(templates::ffi::owner_target_calls(), calls);
    assert_eq!(take_scoped_trace(), "");
}

fn main() {
    use templates::ffi::{TextKind, scoped_text_kind};

    reuse::exercise();
    mixed::exercise();
    composition::exercise();
    container_codec::exercise();
    open_codec::exercise();
    sequences::exercise();
    outcome::exercise();
    arc::exercise();
    arc_threads::exercise();
    collections::exercise();
    mutation::exercise();
    window::exercise();
    text::exercise();
    values::exercise();
    references::exercise();
    native_events::exercise();
    exercise(
        manual::ffi::handle_id,
        manual::ffi::handle_reset,
        manual::ffi::make_handle,
        manual::ffi::release_handle,
    );
    exercise(
        templates::ffi::instance_handle_id,
        templates::ffi::instance_handle_reset,
        templates::ffi::make_instance_handle,
        templates::ffi::release_instance_handle,
    );
    let node = templates::ffi::make_native_handle(5).unwrap();
    assert_eq!(5, node.id());
    let node = templates::ffi::make_native_handle(7).unwrap();
    templates::ffi::save_native_handle(node).unwrap();
    assert_eq!(7, templates::ffi::saved_native_id());

    // The same owning callback through the extension path: Box<Closure> is
    // lifted by ClosureFn into std::function<int32_t(int32_t)>.
    let offset = std::sync::Arc::new(7);
    let weak = std::sync::Arc::downgrade(&offset);
    let closure = templates::Closure::new(move |n| {
        templates::ffi::clear_closure();
        n + *offset
    });
    templates::ffi::install_closure(Box::new(closure)).unwrap();
    assert_eq!(12, templates::ffi::invoke_closure(5).unwrap());
    assert!(weak.upgrade().is_none());
    assert_eq!(-1, templates::ffi::invoke_closure(5).unwrap());

    // A C++-created owning function called explicitly from Rust.
    let add5 = templates::ffi::make_cxx_function(5);
    assert_eq!(12, templates::ffi::call_cxx_function(&add5, 7));

    // std::optional<int32_t> through the shared-struct carrier: absent, zero,
    // negative and extreme values keep their presence flag and value.
    let absent = templates::ffi::roundtrip_opt_int(templates::ffi::OptInt {
        present: false,
        value: 0,
    })
    .unwrap();
    assert!(!absent.present);
    assert_eq!(0, absent.value);
    for value in [0, -1, i32::MIN, i32::MAX] {
        let some = templates::ffi::roundtrip_opt_int(templates::ffi::OptInt {
            present: true,
            value,
        })
        .unwrap();
        assert!(some.present);
        assert_eq!(value, some.value);
    }

    // std::optional<MoveOnly> through UniquePtr: null means absence, and a
    // present value is moved, not copied.
    let none = templates::ffi::roundtrip_opt_move(cxx::UniquePtr::null()).unwrap();
    assert!(none.is_null());
    let some = templates::ffi::roundtrip_opt_move(templates::ffi::make_move_only(5)).unwrap();
    assert_eq!(5, some.value());

    // A failing lift leaves the target uncalled and reports the error.
    let err = templates::ffi::failing_opt_move(templates::ffi::make_move_only(3))
        .err()
        .unwrap();
    assert_eq!("move failed", err.what());

    // Codec lifetime contract. A consuming lift is safe when ownership moves
    // into the native value, but a by-value lift cannot keep a view alive for
    // the target call: the owner is gone before observe_codec_target runs.
    let destroyed = templates::ffi::owner_destroyed();
    let calls = templates::ffi::owner_target_calls();
    assert!(!templates::ffi::observe_codec_target(templates::ffi::make_owner(1)).unwrap());
    assert_eq!(1, templates::ffi::owner_destroyed() - destroyed);
    assert_eq!(1, templates::ffi::owner_target_calls() - calls);
    assert_eq!(0, templates::ffi::owner_live());

    // The explicit shim keeps storage at its final address for the call and
    // releases it exactly once afterwards.
    let destroyed = templates::ffi::owner_destroyed();
    assert!(templates::ffi::observe_safe(templates::ffi::make_owner(2)).unwrap());
    assert_eq!(1, templates::ffi::owner_destroyed() - destroyed);
    assert_eq!(0, templates::ffi::owner_live());

    // A throwing target still destroys the storage once.
    let destroyed = templates::ffi::owner_destroyed();
    let err = templates::ffi::observe_safe_throws(templates::ffi::make_owner(3))
        .err()
        .unwrap();
    assert_eq!("safe target threw", err.what());
    assert_eq!(1, templates::ffi::owner_destroyed() - destroyed);
    assert_eq!(0, templates::ffi::owner_live());

    // Second conversion failure: the first argument was already consumed by
    // its codec, released once, and the target is not called.
    let destroyed = templates::ffi::owner_destroyed();
    let calls = templates::ffi::owner_target_calls();
    let err = templates::ffi::observe_pair(templates::ffi::make_owner(4), 0)
        .err()
        .unwrap();
    assert_eq!("second lift threw", err.what());
    assert_eq!(1, templates::ffi::owner_destroyed() - destroyed);
    assert_eq!(0, templates::ffi::owner_target_calls() - calls);
    assert_eq!(0, templates::ffi::owner_live());

    // Target throws after the lift and lower throws after the target: both
    // return the live count to zero with exactly one destruction.
    let destroyed = templates::ffi::owner_destroyed();
    let err = templates::ffi::observe_codec_throws(templates::ffi::make_owner(5))
        .err()
        .unwrap();
    assert_eq!("owner target threw", err.what());
    assert_eq!(1, templates::ffi::owner_destroyed() - destroyed);
    assert_eq!(0, templates::ffi::owner_live());

    let destroyed = templates::ffi::owner_destroyed();
    let err = templates::ffi::observe_lower_throws(templates::ffi::make_owner(6))
        .err()
        .unwrap();
    assert_eq!("owner lower threw", err.what());
    assert_eq!(1, templates::ffi::owner_destroyed() - destroyed);
    assert_eq!(0, templates::ffi::owner_live());

    exercise_scoped_codecs();
    exercise_scoped_threads();

    // Views over stable storage: short, long, empty, embedded NUL and empty
    // slices are all inspected and copied while the storage is alive.
    let cases: [&str; 4] = [
        "",
        "abc",
        "a\0b",
        "this string is definitely longer than the short string optimization buffer",
    ];
    for text in cases {
        let kind = if text.is_empty() {
            TextKind::Empty
        } else {
            TextKind::Nonempty
        };
        assert_eq!(scoped_text_kind(text.to_owned()).unwrap(), kind);
        assert_eq!(templates::ffi::scoped_text(text.to_owned()).unwrap(), text);
        let report = templates::ffi::safe_text_observe(text.to_owned()).unwrap();
        assert!(report.alive);
        assert_eq!(text.len() as u32, report.length);
        assert_eq!(fnv1a(text.as_bytes()), report.hash);
        let copied = templates::ffi::safe_text_copy(text.to_owned()).unwrap();
        assert_eq!(text, copied);
    }
    let bytes: &[u8] = b"";
    let report = templates::ffi::safe_slice_observe(bytes).unwrap();
    assert!(report.alive);
    assert_eq!(0, report.length);
    assert_eq!(fnv1a(bytes), report.hash);
    let bytes: &[u8] = b"a\0bc";
    let report = templates::ffi::safe_slice_observe(bytes).unwrap();
    assert!(report.alive);
    assert_eq!(4, report.length);
    assert_eq!(fnv1a(bytes), report.hash);
    let report = templates::ffi::safe_vec_observe(Vec::new()).unwrap();
    assert!(report.alive);
    assert_eq!(0, report.length);
    let report = templates::ffi::safe_vec_observe(vec![0, 1, 2, 255]).unwrap();
    assert!(report.alive);
    assert_eq!(4, report.length);
    assert_eq!(fnv1a(&[0, 1, 2, 255]), report.hash);

    // O2a: a borrowed native std::optional for an immovable element. Empty and
    // present containers both keep their identity when passed back to C++,
    // and reads perform no construction, copy or move.
    let constructions = templates::ffi::stable_node_constructions();
    let copies = templates::ffi::stable_node_copies();
    let moves = templates::ffi::stable_node_moves();
    let live = templates::ffi::stable_node_live();
    {
        let mut empty = templates::ffi::make_optional_store(false, 0);
        assert!(templates::get_node(empty.get()).is_none());
        assert!(templates::ffi::optional_same(&empty, empty.get()));
        assert_eq!(live, templates::ffi::stable_node_live());
        empty.pin_mut().reset();
        assert!(templates::get_node(empty.get()).is_none());
    }
    {
        let mut store = templates::ffi::make_optional_store(true, 17);
        assert_eq!(1, templates::ffi::stable_node_live() - live);
        assert_eq!(
            1,
            templates::ffi::stable_node_constructions() - constructions
        );
        assert_eq!(copies, templates::ffi::stable_node_copies());
        assert_eq!(moves, templates::ffi::stable_node_moves());

        let opt = store.get();
        assert!(templates::ffi::optional_same(&store, opt));
        let node = templates::get_node(opt).unwrap();
        assert_eq!(17, node.id());
        // Repeat reads return the same address and do not construct or copy.
        let node_again = templates::get_node(store.get()).unwrap();
        assert!(std::ptr::eq(node, node_again));
        assert_eq!(17, node_again.id());
        assert_eq!(copies, templates::ffi::stable_node_copies());
        assert_eq!(moves, templates::ffi::stable_node_moves());
        assert_eq!(
            constructions + 1,
            templates::ffi::stable_node_constructions()
        );
        assert_eq!(1, templates::ffi::stable_node_live() - live);

        // Resetting after the borrow ends destroys the element in place.
        store.pin_mut().reset();
        assert!(templates::get_node(store.get()).is_none());
        assert_eq!(0, templates::ffi::stable_node_live() - live);
    }

    // O2b: the built-in CxxOptional<T> for i32, CxxString and an immovable
    // opaque C++ type in a second bridge module.
    let live = optional::ffi::optional_node_live();
    {
        let empty = optional::ffi::make_cxx_optional_store(false, 0, false, 0, false, "");
        assert!(optional::ffi::optional_same_node(&empty, empty.node()));
        assert!(empty.node().is_none());
        assert!(!empty.node().is_some());
        assert!(empty.node().as_ref().is_none());
        assert!(empty.number().is_none());
        assert!(empty.text().is_none());
        assert_eq!(live, optional::ffi::optional_node_live());
    }
    {
        let store = optional::ffi::make_cxx_optional_store(true, 23, true, -7, true, "a\0b");
        assert_eq!(1, optional::ffi::optional_node_live() - live);
        assert!(store.node().is_some());
        assert!(!store.node().is_none());
        assert_eq!(23, store.node().as_ref().unwrap().id());
        assert!(optional::ffi::optional_same_node(&store, store.node()));
        assert_eq!(-7, *store.number().as_ref().unwrap());
        assert!(optional::ffi::optional_same_int(&store, store.number()));
        let text = store.text().as_ref().unwrap();
        assert_eq!(b"a\0b".as_slice(), text.as_bytes());
        assert!(optional::ffi::optional_same_text(&store, store.text()));
    }
    assert_eq!(0, optional::ffi::optional_node_live() - live);

    // The handwritten owning callback, the reference for a future extension.
    // `manual::Transform` is the Rust struct; the bridge refers to it.
    let offset = 7;
    let transform = manual::Transform::new(move |n| {
        manual::ffi::clear();
        n + offset
    });
    manual::ffi::install(Box::new(transform)).unwrap();
    assert_eq!(12, manual::ffi::invoke_saved(5).unwrap());
    assert_eq!(-1, manual::ffi::invoke_saved(5).unwrap());

    events::exercise();
    optional::exercise_ownership();
    optional::exercise_mutation();
    optional::exercise_batch();
    println!("ok");
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 1469598103934665603u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}
