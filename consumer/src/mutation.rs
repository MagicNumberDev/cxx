//! One private owner, no retained addresses and no structural pin on a slot.
use cxx::{CxxOptional, CxxVector, UniquePtr};
use std::cell::{Cell, RefCell};

type Slots = CxxVector<CxxOptional<ffi::Ticket>>;

struct Session {
    slots: RefCell<UniquePtr<Slots, ffi::Ticket>>,
    rejections: Cell<usize>,
}

fn try_edit(session: &Session) -> bool {
    if session.slots.try_borrow_mut().is_ok() {
        return true;
    }
    session.rejections.set(session.rejections.get() + 1);
    false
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

        type Base;
        type Derived;
        fn make_base(derived: bool) -> Result<UniquePtr<Base>>;
        fn as_base<'a>(value: CxxRef<'a, Derived>) -> CxxRef<'a, Base>;
        fn as_derived<'a>(value: CxxRef<'a, Base>) -> Result<CxxRef<'a, Derived>>;
        fn base_is_adjusted(value: CxxRef<Derived>) -> bool;
        fn is_const(self: CxxRef<Base>) -> bool;
        #[cxx_name = "is_const"]
        fn is_const_mut(self: CxxMut<Base>) -> bool;
        fn derived_drops() -> usize;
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

#[cfg_attr(test, test)]
fn borrowed_casts() {
    let drops = ffi::derived_drops();
    let mut owner = ffi::make_base(true).unwrap();
    // SAFETY: the factory retains no aliases. The casts and overload probes
    // never invalidate the object, retain a pointer or call back into Rust.
    let writable = unsafe { owner.cxx_mut() }.unwrap();
    assert!(!ffi::is_const_mut(writable));
    let base = writable.as_const();
    let derived = ffi::as_derived(base).unwrap();
    assert!(ffi::base_is_adjusted(derived));
    let roundtrip = ffi::as_base(derived);
    assert_eq!(roundtrip.as_ptr(), base.as_ptr());
    assert!(ffi::is_const(roundtrip));
    assert_eq!(ffi::derived_drops(), drops);
    drop(owner);
    assert_eq!(ffi::derived_drops(), drops + 1);

    let plain = ffi::make_base(false).unwrap();
    // SAFETY: the same stable storage contract holds on a failed downcast.
    let base = unsafe { plain.cxx_ref() }.unwrap();
    assert!(ffi::as_derived(base).is_err());
    assert!(ffi::is_const(base));
    drop(plain);
    assert_eq!(ffi::derived_drops(), drops + 1);
}

pub fn exercise() {
    borrowed_casts();
    let drops = ffi::drops();
    assert!(ffi::make_slots(true).is_err());
    assert_eq!(ffi::live(), 0);
    assert_eq!(ffi::drops(), drops + 2);
    let session = Session {
        slots: RefCell::new(ffi::make_slots(false).unwrap()),
        rejections: Cell::new(0),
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
    assert_eq!(ids(&owner), [Some(4), None, Some(3)]);
    assert_eq!(ffi::drops(), drops + 2);

    // Only the failed candidate's resource is destroyed. The old slot stays put.
    let err = ffi::replace(owner.pin_mut(), &session, -1).unwrap_err();
    assert_eq!(err.what(), "ticket construction failed");
    assert_eq!(session.rejections.get(), 1);
    assert_eq!(ids(&owner), [Some(4), None, Some(3)]);
    assert_eq!(ffi::live(), 2);
    assert_eq!(ffi::drops(), drops + 3);
    assert_eq!(ffi::moves(), moves + 2);
    drop(owner);
    assert!(try_edit(&session));

    let mut owner = session.slots.borrow_mut();
    ffi::replace(owner.pin_mut(), &session, 5).unwrap();
    assert_eq!(session.rejections.get(), 2);
    assert_eq!(ids(&owner), [Some(5), None, Some(3)]);
    assert_eq!(ffi::live(), 2);
    assert_eq!(ffi::drops(), drops + 4);
    assert_eq!(ffi::moves(), moves + 3);
    drop(owner);
    assert!(try_edit(&session));
    assert_eq!(session.rejections.get(), 2);

    let mut owner = session.slots.borrow_mut();
    ffi::clear_first(owner.pin_mut()).unwrap();
    assert_eq!(ffi::drops(), drops + 5);
    ffi::clear_first(owner.pin_mut()).unwrap();
    assert_eq!(ffi::drops(), drops + 5);
    assert_eq!(ffi::live(), 1);
    assert_eq!(ids(&owner), [None, None, Some(3)]);
    drop(owner);
    drop(session);
    assert_eq!(ffi::live(), 0);
    assert_eq!(ffi::drops(), drops + 6);
}
