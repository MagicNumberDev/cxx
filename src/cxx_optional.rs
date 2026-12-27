//! Less used details of `CxxOptional` are exposed in this module.
//! `CxxOptional` itself is exposed at the crate root.

#[cfg(any(feature = "c++17", feature = "c++20"))]
use crate::string::CxxString;
use core::ffi::c_void;
use core::fmt::{self, Debug};
use core::marker::{PhantomData, PhantomPinned};
use core::mem::MaybeUninit;

/// Binding to C++ `std::optional<T>`.
///
/// This type is opaque to Rust: the layout of `std::optional<T>` is unknown,
/// so a `CxxOptional<T>` is only ever accessed behind a reference or smart
/// pointer. Reading an optional does not require `T` to be default
/// constructible, copyable or movable.
///
/// # Invariants
///
/// As an invariant of this API and of the `cxx::bridge` macro, Rust code can
/// never obtain a `CxxOptional` by value or construct one from an `Option<T>`.
#[repr(C, packed)]
pub struct CxxOptional<T> {
    _opaque: [*mut c_void; 0],
    _value: PhantomData<T>,
    _pinned: PhantomData<PhantomPinned>,
}

impl<T> CxxOptional<T> {
    /// Returns whether the optional contains a value.
    ///
    /// Matches C++ `std::optional<T>::has_value`.
    pub fn is_some<Tag>(&self) -> bool
    where
        T: OptionalElement<Tag>,
    {
        T::__has_value(self)
    }

    /// Returns whether the optional is empty.
    pub fn is_none<Tag>(&self) -> bool
    where
        T: OptionalElement<Tag>,
    {
        !self.is_some()
    }

    /// Returns a reference to the contained value, or `None` when empty.
    ///
    /// The reference is valid for as long as the borrow of the optional. The
    /// caller must not reset, write or otherwise invalidate the container
    /// through another alias while the borrow is live.
    pub fn as_ref<Tag>(&self) -> Option<&T>
    where
        T: OptionalElement<Tag>,
    {
        let ptr = unsafe { T::__get(self) };
        unsafe { ptr.as_ref() }
    }
}

impl<T> Debug for CxxOptional<T>
where
    T: Debug + OptionalElement,
{
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        self.as_ref().fmt(formatter)
    }
}

/// Trait bound for element types that may be used inside `CxxOptional<T>`.
///
/// The bridge generates it for local elements, including when requested by
/// an explicit `impl CxxOptional<T> {}`.
///
/// # Safety
///
/// The operations must use the exact native element type. The returned pointer
/// must be null for an empty container or point to its live, aligned element
/// for the duration of the shared borrow.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be used as the element of `CxxOptional`",
    note = "for standard types enable the `c++17` feature of the cxx crate and compile the bridge as C++17"
)]
pub unsafe trait OptionalElement<Tag = ()>: Sized {
    #[doc(hidden)]
    fn __typename(f: &mut fmt::Formatter) -> fmt::Result;
    #[doc(hidden)]
    fn __has_value(opt: &CxxOptional<Self>) -> bool;
    #[doc(hidden)]
    unsafe fn __get(opt: &CxxOptional<Self>) -> *const Self;
}

/// Native destruction support, generated separately from read-only access.
///
/// # Safety
/// All methods must operate on the same native unique_ptr specialization,
/// with the pointer-sized representation checked by the C++ implementation.
#[doc(hidden)]
pub unsafe trait OptionalOwner: OptionalElement {
    #[doc(hidden)]
    fn __unique_ptr_null() -> MaybeUninit<*mut c_void>;
    #[doc(hidden)]
    unsafe fn __unique_ptr_raw(raw: *mut CxxOptional<Self>) -> MaybeUninit<*mut c_void>;
    #[doc(hidden)]
    unsafe fn __unique_ptr_get(repr: MaybeUninit<*mut c_void>) -> *const CxxOptional<Self>;
    #[doc(hidden)]
    unsafe fn __unique_ptr_release(repr: MaybeUninit<*mut c_void>) -> *mut CxxOptional<Self>;
    #[doc(hidden)]
    unsafe fn __unique_ptr_drop(repr: MaybeUninit<*mut c_void>);
}

#[cfg(any(feature = "c++17", feature = "c++20"))]
macro_rules! impl_optional_element {
    ($ty:ty, $segment:expr, $name:expr) => {
        const_assert_eq!(0, ::core::mem::size_of::<CxxOptional<$ty>>());
        const_assert_eq!(1, ::core::mem::align_of::<CxxOptional<$ty>>());

        unsafe impl OptionalElement for $ty {
            fn __typename(f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str($name)
            }

            fn __has_value(opt: &CxxOptional<Self>) -> bool {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$ext$2$std$optional$", $segment, "$has_value")]
                    fn __has_value(_: &CxxOptional<$ty>) -> bool;
                }
                unsafe { __has_value(opt) }
            }

            unsafe fn __get(opt: &CxxOptional<Self>) -> *const Self {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$ext$2$std$optional$", $segment, "$get")]
                    fn __get(_: &CxxOptional<$ty>) -> *const $ty;
                }
                unsafe { __get(opt) }
            }
        }
        unsafe impl OptionalOwner for $ty {
            fn __unique_ptr_null() -> MaybeUninit<*mut c_void> {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$", $segment, "$null")]
                    fn __unique_ptr_null(this: *mut MaybeUninit<*mut c_void>);
                }
                let mut repr = MaybeUninit::uninit();
                unsafe { __unique_ptr_null(&mut repr) }
                repr
            }
            unsafe fn __unique_ptr_raw(raw: *mut CxxOptional<Self>) -> MaybeUninit<*mut c_void> {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$", $segment, "$raw")]
                    fn __unique_ptr_raw(this: *mut MaybeUninit<*mut c_void>, raw: *mut CxxOptional<$ty>);
                }
                let mut repr = MaybeUninit::uninit();
                unsafe { __unique_ptr_raw(&mut repr, raw) }
                repr
            }
            unsafe fn __unique_ptr_get(repr: MaybeUninit<*mut c_void>) -> *const CxxOptional<Self> {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$", $segment, "$get")]
                    fn __unique_ptr_get(this: *const MaybeUninit<*mut c_void>) -> *const CxxOptional<$ty>;
                }
                unsafe { __unique_ptr_get(&repr) }
            }
            unsafe fn __unique_ptr_release(mut repr: MaybeUninit<*mut c_void>) -> *mut CxxOptional<Self> {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$", $segment, "$release")]
                    fn __unique_ptr_release(this: *mut MaybeUninit<*mut c_void>) -> *mut CxxOptional<$ty>;
                }
                unsafe { __unique_ptr_release(&mut repr) }
            }
            unsafe fn __unique_ptr_drop(mut repr: MaybeUninit<*mut c_void>) {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$", $segment, "$drop")]
                    fn __unique_ptr_drop(this: *mut MaybeUninit<*mut c_void>);
                }
                unsafe { __unique_ptr_drop(&mut repr) }
            }
        }
    };
}

#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(u8, "u8", "u8");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(u16, "u16", "u16");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(u32, "u32", "u32");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(u64, "u64", "u64");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(usize, "usize", "usize");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(i8, "i8", "i8");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(i16, "i16", "i16");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(i32, "i32", "i32");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(i64, "i64", "i64");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(isize, "isize", "isize");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(f32, "f32", "f32");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(f64, "f64", "f64");
#[cfg(any(feature = "c++17", feature = "c++20"))]
impl_optional_element!(CxxString, "string", "CxxString");

#[cfg(any(feature = "c++17", feature = "c++20"))]
macro_rules! code_unit_element {
    ($ty:ident, $segment:literal) => {
        impl_optional_element!(crate::$ty, $segment, stringify!($ty));
    };
}
#[cfg(any(feature = "c++17", feature = "c++20"))]
for_each_code_unit!(code_unit_element);
#[cfg(any(feature = "c++17", feature = "c++20"))]
for_each_native_string!(code_unit_element);
