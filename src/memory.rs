//! Less used details of `UniquePtr` and `SharedPtr`.
//!
//! The pointer types themselves are exposed at the crate root.

pub use crate::shared_ptr::SharedPtrTarget;
pub use crate::unique_ptr::UniquePtrTarget;
pub use crate::weak_ptr::WeakPtrTarget;
#[doc(no_inline)]
pub use cxx::{SharedPtr, UniquePtr};

use crate::opaque::Opaque;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ops::Deref;
use core::ptr;

#[doc(hidden)]
pub enum UniquePtrKind {}
#[doc(hidden)]
pub enum SharedPtrKind {}
#[doc(hidden)]
pub enum WeakPtrKind {}

/// Shared access to a smart pointer stored inside a native object.
///
/// The bridge uses this opaque view when projecting a nested pointer. The
/// pointer stays in C++ storage. No copy, ownership transfer or reference
/// count change takes place. The type arguments are inferred by the bridge.
#[repr(C)]
pub struct PtrRef<T, Kind, Tag> {
    _opaque: Opaque,
    _types: PhantomData<(T, Kind, Tag)>,
}

/// # Safety
/// The implementation must read the exact C++ pointer specialization. The
/// result of `get` is null or points to a valid `T` for the entire borrow.
/// Weak pointers can only report expiration, never a borrowed target.
#[doc(hidden)]
pub unsafe trait PointerRead<Kind, Tag>: Sized {
    type Output;
    unsafe fn __read(ptr: *const c_void) -> Self::Output;
}

impl<T, Kind, Tag> PtrRef<T, Kind, Tag>
where
    T: PointerRead<Kind, Tag, Output = *const T>,
{
    /// Returns the stored pointer without taking ownership.
    pub fn as_ptr(&self) -> *const T {
        unsafe { T::__read(ptr::from_ref(self).cast()) }
    }

    /// Checks whether the stored pointer is null.
    pub fn is_null(&self) -> bool {
        self.as_ptr().is_null()
    }

    /// Borrows the pointee for at most the lifetime of the enclosing object.
    pub fn as_ref(&self) -> Option<&T> {
        unsafe { self.as_ptr().as_ref() }
    }
}

impl<T, Kind, Tag> Deref for PtrRef<T, Kind, Tag>
where
    T: PointerRead<Kind, Tag, Output = *const T>,
{
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
            .expect("dereferenced a null C++ smart pointer")
    }
}

impl<T, Tag> PtrRef<T, WeakPtrKind, Tag>
where
    T: PointerRead<WeakPtrKind, Tag, Output = bool>,
{
    /// Returns a snapshot of `weak_ptr::expired()`. A false result does
    /// not keep the pointee alive.
    pub fn expired(&self) -> bool {
        unsafe { T::__read(ptr::from_ref(self).cast()) }
    }
}
