use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::ptr::NonNull;

/// A non-owning capability for a C++ `const T&`. Other aliases may mutate T.
/// This type grants no Rust reference, even for read-only access.
///
/// ```compile_fail
/// fn upgrade<'a>(r: cxx::CxxRef<'a, i32>) -> cxx::CxxMut<'a, i32> { r.into() }
/// ```
/// ```compile_fail
/// fn read<'a>(r: cxx::CxxRef<'a, i32>) -> &'a i32 { &*r }
/// ```
/// ```compile_fail
/// fn require_sync<T: Sync>() {}
/// require_sync::<cxx::CxxRef<'static, i32>>();
/// ```
#[repr(transparent)]
pub struct CxxRef<'a, T> {
    ptr: NonNull<T>,
    // Covariant in the borrow, invariant in T (including nested lifetimes).
    // Never used to manufacture a Rust reference or to authorize mutation.
    borrow: PhantomData<&'a UnsafeCell<T>>,
}

/// A non-owning capability for a C++ `T&`. Copies may alias each other.
///
/// Native write permission does not imply exclusive access. Only call operations
/// whose contracts permit the current aliases, including during callbacks.
///
/// ```compile_fail
/// fn exclusive<'a>(mut r: cxx::CxxMut<'a, i32>) -> &'a mut i32 { &mut *r }
/// ```
/// ```compile_fail
/// fn escape(r: cxx::CxxMut<'_, i32>) -> cxx::CxxMut<'static, i32> { r }
/// ```
/// ```compile_fail
/// fn change<'a>(r: cxx::CxxMut<'a, &'static i32>) -> cxx::CxxMut<'a, &'a i32> { r }
/// ```
/// ```compile_fail
/// fn require_send<T: Send>() {}
/// require_send::<cxx::CxxMut<'static, i32>>();
/// ```
///
/// A stored callback must accept a fresh lifetime for each invocation.
/// It cannot keep the incoming capability in its captured state.
///
/// ```compile_fail,E0521
/// use std::cell::Cell;
/// use cxx::CxxMut;
/// fn install(_: impl for<'a> Fn(CxxMut<'a, i32>) + 'static) {}
/// let saved = Cell::new(None::<CxxMut<'static, i32>>);
/// install(move |event| saved.set(Some(event)));
/// ```
#[repr(transparent)]
pub struct CxxMut<'a, T> {
    ptr: NonNull<T>,
    borrow: PhantomData<&'a UnsafeCell<T>>,
}

macro_rules! capability {
    ($name:ident, $permission:ident $(, $cast:ident)?) => {
        impl<T> Copy for $name<'_, T> {}
        impl<T> Clone for $name<'_, T> {
            fn clone(&self) -> Self { *self }
        }
        impl<'a, T> $name<'a, T> {
            /// Wraps a native pointer, returning `None` for null.
            ///
            /// # Safety
            /// A non-null pointer must designate the correctly adjusted live T
            /// for all of `'a` with the indicated C++ access rights. Preserve
            /// provenance, alignment, and stability. All safe native operations
            /// on the resulting capability must be valid even with aliases,
            /// Rust borrows and reentrant calls. For `CxxMut` the pointer must
            /// permit writes. A cast from a shared Rust reference cannot supply
            /// that permission.
            pub unsafe fn from_raw(ptr: *$permission T) -> Option<Self> {
                // NonNull stores a mutable raw pointer. Only CxxMut can
                // expose that pointer without restoring const qualification.
                NonNull::new(ptr$(.$cast())?).map(|ptr| Self { ptr, borrow: PhantomData })
            }

            /// Returns the original pointer without creating a Rust borrow.
            pub fn as_ptr(self) -> *$permission T { self.ptr.as_ptr() }
        }
    };
}
capability!(CxxRef, const, cast_mut);
capability!(CxxMut, mut);

impl<'a, T> CxxMut<'a, T> {
    /// Drops write permission without changing the target or its lifetime.
    pub fn as_const(self) -> CxxRef<'a, T> {
        CxxRef {
            ptr: self.ptr,
            borrow: PhantomData,
        }
    }
}

impl<'a, T> From<CxxMut<'a, T>> for CxxRef<'a, T> {
    fn from(value: CxxMut<'a, T>) -> Self {
        value.as_const()
    }
}
