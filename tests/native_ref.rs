use cxx::{CxxMut, CxxRef};
use std::{mem, ptr};

#[test]
fn capability_identity_and_lifetime() {
    struct Target(u32);
    let mut target = Target(24);
    let raw = ptr::addr_of_mut!(target);
    // SAFETY: local live storage, no overlapping Rust access or relocation.
    let a = unsafe { CxxMut::from_raw(raw).unwrap() };
    let b = a;
    let read = a.as_const();
    assert_eq!(b.as_ptr(), raw);
    assert_eq!(read.as_ptr(), raw.cast_const());
    assert_eq!(CxxRef::from(b).as_ptr(), read.as_ptr());
    assert_eq!(mem::size_of_val(&a), mem::size_of_val(&raw));
    assert_eq!(mem::align_of_val(&read), mem::align_of_val(&raw));
    assert!(!mem::needs_drop::<CxxMut<Target>>());
    assert!(unsafe { CxxRef::<Target>::from_raw(ptr::null()) }.is_none());
    assert!(unsafe { CxxMut::<Target>::from_raw(ptr::null_mut()) }.is_none());
    assert_eq!(target.0, 24);
}
