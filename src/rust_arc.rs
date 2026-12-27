//! Each live handle owns one raw Arc or Weak reference. Only Rust touches the
//! control block. The operation table is shared by all handles to a given T.
use alloc::sync::{Arc, Weak};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{self, ManuallyDrop};
use core::ptr;

type Raw = *const c_void;

#[repr(C)]
struct ArcOps {
    clone_arc: unsafe extern "C" fn(Raw),
    drop_arc: unsafe extern "C" fn(Raw),
    downgrade: unsafe extern "C" fn(Raw) -> Raw,
    clone_weak: unsafe extern "C" fn(Raw) -> Raw,
    drop_weak: unsafe extern "C" fn(Raw),
    upgrade: unsafe extern "C" fn(Raw) -> Raw,
}

// All callbacks are paired with pointers produced by this T's into_raw.
// A borrowed owner keeps its count for the duration of the call. The two
// drop callbacks consume exactly one count. No unwind may cross this ABI.
fn operations<T: Send + Sync + 'static>() -> &'static ArcOps {
    unsafe extern "C" fn clone_arc<T>(p: Raw) {
        unsafe { Arc::increment_strong_count(p.cast::<T>()) }
    }
    unsafe extern "C" fn drop_arc<T>(p: Raw) {
        unsafe { Arc::decrement_strong_count(p.cast::<T>()) }
    }
    unsafe extern "C" fn downgrade<T>(p: Raw) -> Raw {
        let owner = ManuallyDrop::new(unsafe { Arc::from_raw(p.cast::<T>()) });
        Weak::into_raw(Arc::downgrade(&owner)).cast()
    }
    unsafe extern "C" fn clone_weak<T>(p: Raw) -> Raw {
        let weak = ManuallyDrop::new(unsafe { Weak::from_raw(p.cast::<T>()) });
        Weak::into_raw(Weak::clone(&weak)).cast()
    }
    unsafe extern "C" fn drop_weak<T>(p: Raw) {
        drop(unsafe { Weak::from_raw(p.cast::<T>()) });
    }
    unsafe extern "C" fn upgrade<T>(p: Raw) -> Raw {
        let weak = ManuallyDrop::new(unsafe { Weak::from_raw(p.cast::<T>()) });
        weak.upgrade()
            .map_or(ptr::null(), |arc| Arc::into_raw(arc).cast())
    }
    &ArcOps {
        clone_arc: clone_arc::<T>,
        drop_arc: drop_arc::<T>,
        downgrade: downgrade::<T>,
        clone_weak: clone_weak::<T>,
        drop_weak: drop_weak::<T>,
        upgrade: upgrade::<T>,
    }
}

// Mirrors rust::Arc and rust::Weak. The type parameter prevents a safe
// conversion to an unrelated target, including through a nested carrier.
#[doc(hidden)]
#[repr(C)]
pub struct RustArc<T, const WEAK: bool> {
    ptr: Raw,
    ops: &'static ArcOps,
    target: PhantomData<T>,
}

// Keep in sync with the C++ layout assertions in include/cxx.h. Both handles
// are exactly two pointers in this order, with no padding before the pointer.
const_assert_eq!(
    mem::size_of::<RustArc<(), false>>(),
    2 * mem::size_of::<*const c_void>()
);
const_assert_eq!(
    mem::size_of::<RustArc<(), true>>(),
    2 * mem::size_of::<*const c_void>()
);
const_assert_eq!(
    mem::align_of::<RustArc<(), false>>(),
    mem::align_of::<*const c_void>()
);
const_assert_eq!(
    mem::align_of::<RustArc<(), true>>(),
    mem::align_of::<*const c_void>()
);
const_assert_eq!(mem::offset_of!(RustArc<(), false>, ptr), 0);
const_assert_eq!(
    mem::offset_of!(RustArc<(), false>, ops),
    mem::size_of::<*const c_void>()
);
const_assert_eq!(mem::offset_of!(RustArc<(), true>, ptr), 0);
const_assert_eq!(
    mem::offset_of!(RustArc<(), true>, ops),
    mem::size_of::<*const c_void>()
);

impl<T: Send + Sync + 'static> RustArc<T, false> {
    pub fn from_arc(arc: Arc<T>) -> Self {
        Self {
            ptr: Arc::into_raw(arc).cast(),
            ops: operations::<T>(),
            target: PhantomData,
        }
    }

    /// # Panics
    /// Panics if C++ passes a moved-from `rust::Arc` across the bridge.
    pub fn into_arc(self) -> Arc<T> {
        let this = ManuallyDrop::new(self);
        assert!(!this.ptr.is_null(), "moved-from rust::Arc");
        // SAFETY: the matching strong count is transferred to the caller.
        unsafe { Arc::from_raw(this.ptr.cast()) }
    }
}

impl<T: Send + Sync + 'static> RustArc<T, true> {
    pub fn from_weak(weak: Weak<T>) -> Self {
        Self {
            ptr: Weak::into_raw(weak).cast(),
            ops: operations::<T>(),
            target: PhantomData,
        }
    }

    /// A moved-from C++ weak handle is empty and owns no weak count.
    pub fn into_weak(self) -> Weak<T> {
        let this = ManuallyDrop::new(self);
        if this.ptr.is_null() {
            return Weak::new();
        }
        // SAFETY: includes the sentinel from Weak::new(). No dereference occurs.
        unsafe { Weak::from_raw(this.ptr.cast()) }
    }
}

impl<T, const WEAK: bool> Drop for RustArc<T, WEAK> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            let release = if WEAK {
                self.ops.drop_weak
            } else {
                self.ops.drop_arc
            };
            // SAFETY: the live count belongs to this handle and table.
            unsafe { release(self.ptr) }
        }
    }
}

#[cfg(all(test, feature = "alloc", target_has_atomic = "ptr"))]
mod tests;
