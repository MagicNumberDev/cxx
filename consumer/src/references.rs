//! The player owns stable inventory storage. No operation on these handles
//! invalidates it. The C++ functions permit aliasing, including same(a, a).
#[cxx::bridge(namespace = "access_test")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/references.hpp");
        type Inventory;
        type Player;
        fn player() -> Result<UniquePtr<Player>>;
        #[cxx_name = "getInventory"]
        unsafe fn inventory<'a>(self: &'a Player) -> CxxMut<'a, Inventory>;
        fn same(a: CxxMut<Inventory>, b: CxxMut<Inventory>) -> bool;
        #[rust_name = "inspect_read"]
        fn inspect(v: CxxRef<'_, Inventory>) -> i32;
        #[cxx_name = "inspect"]
        fn inspect_write(v: CxxMut<'_, Inventory>) -> i32;
        fn read(v: CxxRef<Inventory>) -> CxxRef<Inventory>;
        fn checked<'a>(v: CxxMut<'a, Inventory>, fail: bool) -> Result<CxxMut<'a, Inventory>>;
        fn active() -> i32;
        fn shared_inventory() -> Result<SharedPtr<Inventory>>;
        fn owners(p: &SharedPtr<Inventory>) -> usize;
        fn unique_inventory() -> Result<UniquePtr<Inventory>>;
        fn adjusted(v: CxxRef<Inventory>) -> bool;
        fn clear(self: CxxMut<'_, Inventory>);
        fn size(self: CxxRef<'_, Inventory>) -> i32;
        #[cxx_name = "mode"]
        fn read_mode(self: CxxRef<Inventory>) -> i32;
        #[cxx_name = "mode"]
        fn write_mode(self: CxxMut<Inventory>) -> i32;
        fn roundtrip(v: CxxMut<Inventory>) -> CxxMut<Inventory>;
    }
    extern "Rust" {
        fn rust_identity(v: CxxMut<Inventory>) -> CxxMut<Inventory>;
    }
}

fn rust_identity(v: cxx::CxxMut<'_, ffi::Inventory>) -> cxx::CxxMut<'_, ffi::Inventory> {
    v
}

pub fn exercise() {
    let shared = ffi::shared_inventory().unwrap();
    let copy = shared.clone();
    assert_eq!(ffi::owners(&shared), 2);
    // SAFETY: the aliased inventory is a stable subobject of the owned User.
    // Only these handles access it, synchronously, without Rust target borrows.
    unsafe {
        let a = shared.cxx_mut().unwrap();
        let b = copy.cxx_mut().unwrap();
        let read = shared.cxx_ref().unwrap();
        assert!(ffi::same(a, b));
        assert_eq!(ffi::owners(&shared), 2);
        assert_eq!(ffi::size(read), 17);
        ffi::clear(b);
        assert_eq!(ffi::size(read), 0);
        assert_eq!(ffi::owners(&copy), 2);
        let null = cxx::SharedPtr::<ffi::Inventory>::null();
        assert!(null.cxx_ref().is_none() && null.cxx_mut().is_none());
    }
    drop(copy);
    assert_eq!(ffi::owners(&shared), 1);
    let mut unique = ffi::unique_inventory().unwrap();
    // SAFETY: fresh unaliased storage. Each operation preserves the object.
    unsafe {
        let p = unique.cxx_ref().unwrap().as_ptr();
        let v = unique.cxx_mut().unwrap();
        assert_eq!(v.as_const().as_ptr(), p);
        ffi::clear(v);
        assert_eq!(ffi::size(v.into()), 0);
        let mut null = cxx::UniquePtr::<ffi::Inventory>::null();
        assert!(null.cxx_ref().is_none() && null.cxx_mut().is_none());
    }
    let player = ffi::player().unwrap();
    // SAFETY: User owns a stable mutable Storage subobject for the entire
    // borrow of player. Inventory operations allow aliases and never replace
    // the storage, including when both handles designate the same object.
    let (a, b) = unsafe { (player.inventory(), player.inventory()) };
    assert!(ffi::same(a, b));
    assert_eq!(ffi::inspect_read(a.as_const()), 17);
    assert_eq!(ffi::inspect_write(a), -1);
    assert_eq!(ffi::read(b.into()).as_ptr(), a.as_ptr().cast_const());
    assert_eq!(ffi::roundtrip(a).as_ptr(), b.as_ptr());
    assert_eq!(ffi::checked(b, false).unwrap().as_ptr(), a.as_ptr());
    assert!(ffi::checked(a, true).is_err());
    assert_eq!(ffi::active(), 0);
    assert!(ffi::adjusted(a.into()));
    assert_eq!(ffi::read_mode(a.into()), 123);
    assert_eq!(ffi::write_mode(b), -123);
    assert_eq!(ffi::size(a.into()), 17);
    ffi::clear(a);
    ffi::clear(b);
    assert_eq!(ffi::size(b.into()), 0);
}
