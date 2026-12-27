#[cfg(feature = "c++20")]
use crate::CxxChar8;
use crate::{
    CxxBasicStringView, CxxChar16, CxxChar32, CxxString, CxxWChar, ExternType, kind, type_id,
};
use core::ffi::c_char;
use core::marker::{PhantomData, PhantomPinned};
use core::slice;

mod private {
    pub trait Sealed {}
}

/// Selects the standard string specialization for a native code unit.
pub trait CxxCharacter: private::Sealed {
    /// The opaque `std::basic_string` for this character.
    type String: ExternType<Kind = kind::Opaque>;
}

/// The native standard string for the given character. `c_char` selects the
/// original `CxxString`, including its existing ABI and pinned operations.
pub type CxxBasicString<C> = <C as CxxCharacter>::String;

impl private::Sealed for c_char {}
impl CxxCharacter for c_char {
    type String = CxxString;
}

impl CxxString {
    /// The native `char` units of this string, excluding its terminator.
    pub fn as_units(&self) -> &[c_char] {
        self.as_view().as_units()
    }
}

macro_rules! native_string {
    ($name:ident, $unit:ident, $native:literal, $symbol:literal) => {
        #[doc = concat!("An opaque C++ `", $native, "`. Borrow with `&` or own via `UniquePtr`.")]
        #[repr(C)]
        pub struct $name {
            _opaque: [*const $unit; 0],
            _pinned: PhantomData<PhantomPinned>,
        }

        unsafe impl ExternType for $name {
            type Id = type_id!($native);
            type Kind = kind::Opaque;
        }

        impl private::Sealed for $unit {}
        impl CxxCharacter for $unit {
            type String = $name;
        }

        impl $name {
            /// Returns the number of code units excluding the terminator.
            pub fn len(&self) -> usize {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$ext$2$", $symbol, "$size")]
                    fn size(s: &$name) -> usize;
                }
                unsafe { size(self) }
            }

            /// Returns whether the string contains no code units.
            pub fn is_empty(&self) -> bool {
                self.len() == 0
            }

            /// Pointer to the original null-terminated storage.
            pub fn as_ptr(&self) -> *const $unit {
                unsafe extern "C" {
                    #[link_name = concat!("cxxbridge1$ext$2$", $symbol, "$data")]
                    fn data(s: &$name) -> *const $unit;
                }
                unsafe { data(self) }
            }

            /// Borrows all code units without transcoding or truncating at NUL.
            pub fn as_units(&self) -> &[$unit] {
                // basic_string guarantees contiguous storage including a
                // terminator. No mutation is permitted through other aliases.
                unsafe { slice::from_raw_parts(self.as_ptr(), self.len()) }
            }

            /// Projects a by-value view tied to this borrow.
            pub fn as_view(&self) -> CxxBasicStringView<'_, $unit> {
                CxxBasicStringView::from_units(self.as_units())
            }
        }

        impl<'a> From<&'a $name> for CxxBasicStringView<'a, $unit> {
            fn from(s: &'a $name) -> Self {
                s.as_view()
            }
        }
    };
}

#[cfg(feature = "c++20")]
native_string!(CxxU8String, CxxChar8, "std::u8string", "u8string");
native_string!(CxxU16String, CxxChar16, "std::u16string", "u16string");
native_string!(CxxU32String, CxxChar32, "std::u32string", "u32string");
native_string!(CxxWString, CxxWChar, "std::wstring", "wstring");
