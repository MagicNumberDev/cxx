use crate::shared_ptr::{SharedPtr, SharedPtrTarget};
use crate::string::CxxString;
use core::ffi::c_void;
use core::fmt::{self, Debug};
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr;

/// Binding to C++ `std::weak_ptr<T>`.
///
/// The typical way to construct a WeakPtr from Rust is by [downgrading] from a
/// SharedPtr.
///
/// [downgrading]: crate::SharedPtr::downgrade
#[repr(C)]
pub struct WeakPtr<T, Tag = ()>
where
    T: WeakPtrTarget<Tag>,
{
    repr: [MaybeUninit<*mut c_void>; 2],
    ty: PhantomData<(T, fn() -> Tag)>,
}

impl<T, Tag> WeakPtr<T, Tag>
where
    T: WeakPtrTarget<Tag>,
{
    /// Makes a new WeakPtr wrapping a null pointer.
    ///
    /// Matches the behavior of default-constructing a std::weak\_ptr.
    pub fn null() -> Self {
        let mut weak_ptr = MaybeUninit::<WeakPtr<T, Tag>>::uninit();
        let new = weak_ptr.as_mut_ptr().cast();
        unsafe {
            T::__null(new);
            weak_ptr.assume_init()
        }
    }

    /// Upgrades a non-owning reference into an owning reference if possible,
    /// otherwise to a null reference.
    ///
    /// Matches the behavior of [std::weak_ptr\<T\>::lock](https://en.cppreference.com/w/cpp/memory/weak_ptr/lock).
    pub fn upgrade<Other>(&self) -> SharedPtr<T, Other>
    where
        T: SharedPtrTarget<Other>,
    {
        let this = ptr::from_ref::<Self>(self).cast::<c_void>();
        let mut shared_ptr = MaybeUninit::<SharedPtr<T, Other>>::uninit();
        let new = shared_ptr.as_mut_ptr().cast();
        unsafe {
            T::__upgrade(this, new);
            shared_ptr.assume_init()
        }
    }
}

unsafe impl<T, Tag> Send for WeakPtr<T, Tag> where T: Send + Sync + WeakPtrTarget<Tag> {}
unsafe impl<T, Tag> Sync for WeakPtr<T, Tag> where T: Send + Sync + WeakPtrTarget<Tag> {}

impl<T, Tag> Clone for WeakPtr<T, Tag>
where
    T: WeakPtrTarget<Tag>,
{
    fn clone(&self) -> Self {
        let mut weak_ptr = MaybeUninit::<WeakPtr<T, Tag>>::uninit();
        let new = weak_ptr.as_mut_ptr().cast();
        let this = ptr::from_ref::<Self>(self).cast::<c_void>();
        unsafe {
            T::__clone(this, new);
            weak_ptr.assume_init()
        }
    }
}

impl<T, Tag> Drop for WeakPtr<T, Tag>
where
    T: WeakPtrTarget<Tag>,
{
    fn drop(&mut self) {
        let this = ptr::from_mut::<Self>(self).cast::<c_void>();
        unsafe { T::__drop(this) }
    }
}

impl<T, Tag> Debug for WeakPtr<T, Tag>
where
    T: Debug + WeakPtrTarget<Tag> + SharedPtrTarget<Tag>,
{
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        Debug::fmt(&self.upgrade(), formatter)
    }
}

/// Trait bound for types which may be used as the `T` inside of a `WeakPtr<T>`
/// in generic code.
///
/// This trait has no publicly callable or implementable methods. Implementing
/// it outside of the CXX codebase is not supported.
pub unsafe trait WeakPtrTarget<Tag = ()> {
    #[doc(hidden)]
    fn __typename(f: &mut fmt::Formatter) -> fmt::Result;
    #[doc(hidden)]
    unsafe fn __null(new: *mut c_void);
    #[doc(hidden)]
    unsafe fn __clone(this: *const c_void, new: *mut c_void);
    #[doc(hidden)]
    unsafe fn __downgrade(shared: *const c_void, new: *mut c_void);
    #[doc(hidden)]
    unsafe fn __upgrade(weak: *const c_void, shared: *mut c_void);
    #[doc(hidden)]
    unsafe fn __drop(this: *mut c_void);
}

macro_rules! impl_weak_ptr_target {
    ($segment:expr, $name:expr, $ty:ty) => {
        unsafe impl WeakPtrTarget for $ty {
            fn __typename(f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str($name)
            }
            unsafe fn __null(new: *mut c_void) {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$std$weak_ptr$", $segment, "$null")]
                    fn __null(new: *mut c_void);
                }
                unsafe { __null(new) }
            }
            unsafe fn __clone(this: *const c_void, new: *mut c_void) {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$std$weak_ptr$", $segment, "$clone")]
                    fn __clone(this: *const c_void, new: *mut c_void);
                }
                unsafe { __clone(this, new) }
            }
            unsafe fn __downgrade(shared: *const c_void, weak: *mut c_void) {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$std$weak_ptr$", $segment, "$downgrade")]
                    fn __downgrade(shared: *const c_void, weak: *mut c_void);
                }
                unsafe { __downgrade(shared, weak) }
            }
            unsafe fn __upgrade(weak: *const c_void, shared: *mut c_void) {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$std$weak_ptr$", $segment, "$upgrade")]
                    fn __upgrade(weak: *const c_void, shared: *mut c_void);
                }
                unsafe { __upgrade(weak, shared) }
            }
            unsafe fn __drop(this: *mut c_void) {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$std$weak_ptr$", $segment, "$drop")]
                    fn __drop(this: *mut c_void);
                }
                unsafe { __drop(this) }
            }
        }
    };
}

macro_rules! impl_weak_ptr_target_for_primitive {
    ($ty:ident) => {
        impl_weak_ptr_target!(stringify!($ty), stringify!($ty), $ty);
    };
}

impl_weak_ptr_target_for_primitive!(bool);
impl_weak_ptr_target_for_primitive!(u8);
impl_weak_ptr_target_for_primitive!(u16);
impl_weak_ptr_target_for_primitive!(u32);
impl_weak_ptr_target_for_primitive!(u64);
impl_weak_ptr_target_for_primitive!(usize);
impl_weak_ptr_target_for_primitive!(i8);
impl_weak_ptr_target_for_primitive!(i16);
impl_weak_ptr_target_for_primitive!(i32);
impl_weak_ptr_target_for_primitive!(i64);
impl_weak_ptr_target_for_primitive!(isize);
impl_weak_ptr_target_for_primitive!(f32);
impl_weak_ptr_target_for_primitive!(f64);

impl_weak_ptr_target!("string", "CxxString", CxxString);

macro_rules! code_unit_target {
    ($ty:ident, $segment:literal) => {
        impl_weak_ptr_target!($segment, stringify!($ty), crate::$ty);
    };
}
for_each_code_unit!(code_unit_target);
for_each_native_string!(code_unit_target);
