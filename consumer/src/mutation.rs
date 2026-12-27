//! One private owner, no retained addresses and no structural pin on a slot.
use cxx::{CxxOptional, CxxVector, UniquePtr};
use std::cell::{Cell, RefCell};

type Slots = CxxVector<CxxOptional<ffi::Ticket>>;

struct Session {
    slots: RefCell<UniquePtr<Slots, ffi::Ticket>>,
    callbacks: Cell<usize>,
}

fn try_edit(session: &Session) -> bool {
    session.callbacks.set(session.callbacks.get() + 1);
    session.slots.try_borrow_mut().is_ok()
}

#[cxx::bridge(namespace = "mutation")]
mod ffi {
    extern "Rust" {
        type Session;
        fn try_edit(session: &Session) -> bool;
    }
    unsafe extern "C++" {
        include!("demo/mutation.hpp");
        type Ticket;
        fn id(self: &Ticket) -> i32;
        fn make_slots(fail: bool) -> Result<UniquePtr<CxxVector<CxxOptional<Ticket>>>>;
        fn replace(
            slots: Pin<&mut CxxVector<CxxOptional<Ticket>>>,
            session: &Session,
            id: i32,
        ) -> Result<()>;
        fn update_first(slots: Pin<&mut CxxVector<CxxOptional<Ticket>>>, id: i32) -> Result<()>;
        fn clear_first(slots: Pin<&mut CxxVector<CxxOptional<Ticket>>>) -> Result<()>;
        fn live() -> usize;
        fn moves() -> usize;
        fn drops() -> usize;
    }
    #[cxx_reserve]
    impl CxxVector<CxxOptional<Ticket>> {}
}

fn ids(slots: &Slots) -> Vec<Option<i32>> {
    slots
        .iter()
        .map(|slot| slot.as_ref().map(ffi::Ticket::id))
        .collect()
}

pub fn exercise() {
    let drops = ffi::drops();
    assert!(ffi::make_slots(true).is_err());
    assert_eq!(ffi::live(), 0);
    assert_eq!(ffi::drops(), drops + 2);
    let session = Session {
        slots: RefCell::new(ffi::make_slots(false).unwrap()),
        callbacks: Cell::new(0),
    };
    let mut owner = session.slots.borrow_mut();
    let moves = ffi::moves();
    let old_capacity = owner.capacity();
    assert_eq!(ids(&owner), [Some(1), None, Some(3)]);
    // SAFETY: RefMut excludes other access. Neither the move constructor nor
    // the allocator retains pointers or calls out. No slot has been pinned.
    unsafe { owner.pin_mut().try_reserve(old_capacity + 1) }.unwrap();
    assert!(owner.capacity() > old_capacity);
    assert_eq!(ffi::moves(), moves + 2);
    assert_eq!(ffi::live(), 2);
    let capacity = owner.capacity();
    // Exercise Rust checked addition and a C++ length_error separately.
    for extra in [usize::MAX, usize::MAX - owner.len()] {
        // SAFETY: same exclusive allocation and relocation contract as above.
        assert!(unsafe { owner.pin_mut().try_reserve(extra) }.is_err());
        assert_eq!(owner.capacity(), capacity);
        assert_eq!(ids(&owner), [Some(1), None, Some(3)]);
    }
    ffi::update_first(owner.pin_mut(), 4).unwrap();
    assert!(ffi::replace(owner.pin_mut(), &session, -1).is_err());
    assert_eq!(ids(&owner), [Some(4), None, Some(3)]);
    assert_eq!(ffi::live(), 2);
    ffi::replace(owner.pin_mut(), &session, 5).unwrap();
    assert_eq!(session.callbacks.get(), 2);
    assert_eq!(ids(&owner), [Some(5), None, Some(3)]);
    ffi::clear_first(owner.pin_mut()).unwrap();
    ffi::clear_first(owner.pin_mut()).unwrap();
    assert_eq!(ffi::live(), 1);
    assert_eq!(ids(&owner), [None, None, Some(3)]);
    drop(owner);
    assert!(try_edit(&session));
    drop(session);
    assert_eq!(ffi::live(), 0);
    assert_eq!(ffi::drops(), drops + 6);
}
