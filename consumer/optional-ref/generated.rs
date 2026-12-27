//! Standalone C++26 bridge. Its native signatures require optional<T&>.
#[cxx::bridge(namespace = "ref26")]
mod ffi {
    unsafe extern "C++" {
        include!("generated.hpp");
        fn read(v: Option<CxxRef<i32>>) -> Option<CxxRef<i32>>;
        unsafe fn rebind<'a>(
            v: Option<CxxMut<'a, i32>>,
            other: Option<CxxMut<'a, i32>>,
        ) -> Option<CxxMut<'a, i32>>;
        unsafe fn checked(v: Option<CxxMut<i32>>, fail: bool) -> Result<Option<CxxMut<i32>>>;
    }
    extern "Rust" {
        fn rust_read(v: Option<CxxRef<i32>>) -> Option<CxxRef<i32>>;
        fn rust_write(v: Option<CxxMut<i32>>) -> Option<CxxMut<i32>>;
        fn rust_checked(v: Option<CxxMut<i32>>) -> Result<Option<CxxMut<i32>>>;
    }
}

use cxx::{CxxMut, CxxRef};
fn rust_read(v: Option<CxxRef<'_, i32>>) -> Option<CxxRef<'_, i32>> {
    v
}
fn rust_write(v: Option<CxxMut<'_, i32>>) -> Option<CxxMut<'_, i32>> {
    v
}
fn rust_checked(v: Option<CxxMut<'_, i32>>) -> Result<Option<CxxMut<'_, i32>>, &'static str> {
    Ok(v)
}

fn main() {
    let (mut a, mut b) = (5, 7);
    let pa = std::ptr::addr_of_mut!(a);
    let pb = std::ptr::addr_of_mut!(b);
    // SAFETY: local stable storage, no simultaneous Rust references. rebind
    // increments the first target and returns the second. Neither escapes.
    unsafe {
        let first = CxxMut::from_raw(pa);
        let other = CxxMut::from_raw(pb);
        assert!(ffi::read(None).is_none());
        assert_eq!(
            ffi::read(first.map(CxxMut::as_const)).unwrap().as_ptr(),
            pa.cast_const()
        );
        assert!(ffi::rebind(None, None).is_none());
        assert_eq!(ffi::rebind(first, first).unwrap().as_ptr(), pa);
        assert_eq!(ffi::rebind(first, other).unwrap().as_ptr(), pb);
        assert!(ffi::checked(first, true).is_err());
        assert!(ffi::checked(None, false).unwrap().is_none());
        assert_eq!(ffi::checked(first, false).unwrap().unwrap().as_ptr(), pa);
    }
    assert_eq!((a, b), (7, 7));
}
