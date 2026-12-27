use crate::{CxxChar8, CxxChar16, CxxChar32, CxxString, CxxWChar};
#[cfg(feature = "alloc")]
use alloc::borrow::Cow;
#[cfg(feature = "alloc")]
use alloc::string::{FromUtf16Error, String};
use core::char::{self, CharTryFromError, DecodeUtf16};
use core::ffi::c_char;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::slice;
use core::str::{self, Utf8Error};

// Lifetime-independent ABI for both direct and out-parameter returns. The
// public Rust signature supplies the lifetime at the boundary.
#[doc(hidden)]
#[repr(C)]
pub struct ViewRepr {
    data: *const c_void,
    len: usize,
}

impl ViewRepr {
    pub fn from_view<C>(v: CxxBasicStringView<'_, C>) -> Self {
        Self {
            data: v.data.cast(),
            len: v.len,
        }
    }

    pub unsafe fn into_view<'a, C>(self) -> CxxBasicStringView<'a, C> {
        CxxBasicStringView {
            data: self.data.cast(),
            len: self.len,
            borrow: PhantomData,
        }
    }
}

/// A borrowed sequence of native C++ code units.
///
/// The bridge passes this representation by value and constructs a native
/// `std::basic_string_view` in C++. Its layout need not match the STL's.
/// Copying a view never extends the lifetime of its backing storage.
///
/// # Safety of foreign implementations
///
/// Returned views must reference initialized, aligned storage that stays
/// readable and unmodified for `'a`. The length is in code units, and the
/// full byte range must fit in `isize`. Only empty views may have null data.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct CxxBasicStringView<'a, C> {
    data: *const C,
    len: usize,
    borrow: PhantomData<&'a [C]>,
}

/// A `std::string_view`. Its bytes need not be UTF-8.
pub type CxxStringView<'a> = CxxBasicStringView<'a, c_char>;
/// A `std::u8string_view` (C++20).
pub type CxxU8StringView<'a> = CxxBasicStringView<'a, CxxChar8>;
/// A `std::u16string_view`, including potentially unpaired surrogates.
pub type CxxU16StringView<'a> = CxxBasicStringView<'a, CxxChar16>;
/// A `std::u32string_view`, including potentially invalid scalar values.
pub type CxxU32StringView<'a> = CxxBasicStringView<'a, CxxChar32>;
/// A `std::wstring_view`. The interpretation of wide characters is platform dependent.
pub type CxxWStringView<'a> = CxxBasicStringView<'a, CxxWChar>;

impl<'a, C> CxxBasicStringView<'a, C> {
    /// Borrows the supplied code units without validating or transcoding them.
    pub fn from_units(units: &'a [C]) -> Self {
        Self {
            data: units.as_ptr(),
            len: units.len(),
            borrow: PhantomData,
        }
    }

    /// Number of code units, including any embedded NULs.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the view has length zero.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Pointer to the original storage. May be null for an empty native view.
    pub fn as_ptr(&self) -> *const C {
        self.data
    }

    /// Borrows the complete sequence, without requiring a terminator.
    pub fn as_units(&self) -> &'a [C] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: constructors borrow a slice or receive the documented
        // foreign storage guarantee. Rust slice pointers must be non-null.
        unsafe { slice::from_raw_parts(self.data, self.len) }
    }
}

impl<'a> From<&'a [u8]> for CxxStringView<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        Self {
            data: bytes.as_ptr().cast(),
            len: bytes.len(),
            borrow: PhantomData,
        }
    }
}

impl<'a> From<&'a str> for CxxStringView<'a> {
    fn from(s: &'a str) -> Self {
        s.as_bytes().into()
    }
}

#[cfg(feature = "alloc")]
impl<'a> From<&'a String> for CxxStringView<'a> {
    fn from(s: &'a String) -> Self {
        s.as_str().into()
    }
}

impl<'a> From<&'a CxxString> for CxxStringView<'a> {
    fn from(s: &'a CxxString) -> Self {
        s.as_bytes().into()
    }
}

impl CxxString {
    /// Borrows this native string as a `std::string_view`.
    pub fn as_view(&self) -> CxxStringView<'_> {
        self.into()
    }
}

macro_rules! byte_view {
    ($view:ident) => {
        impl<'a> $view<'a> {
            /// All bytes, without validation.
            pub fn as_bytes(&self) -> &'a [u8] {
                let units = self.as_units();
                // Both char and char8_t are checked one-byte code units.
                unsafe { slice::from_raw_parts(units.as_ptr().cast(), units.len()) }
            }

            /// Validates UTF-8 without allocating.
            pub fn to_str(&self) -> Result<&'a str, Utf8Error> {
                str::from_utf8(self.as_bytes())
            }

            /// Replaces invalid UTF-8 sequences with U+FFFD.
            #[cfg(feature = "alloc")]
            pub fn to_string_lossy(&self) -> Cow<'a, str> {
                String::from_utf8_lossy(self.as_bytes())
            }
        }
    };
}
byte_view!(CxxStringView);
byte_view!(CxxU8StringView);

impl<'a> CxxU16StringView<'a> {
    /// The original UTF-16 code units, including unpaired surrogates.
    pub fn as_u16(&self) -> &'a [u16] {
        let units = self.as_units();
        // CxxChar16 is transparent over u16.
        unsafe { slice::from_raw_parts(units.as_ptr().cast(), units.len()) }
    }

    /// Decodes without allocating and reports each unpaired surrogate.
    pub fn decode_utf16(&self) -> DecodeUtf16<impl Iterator<Item = u16> + 'a> {
        char::decode_utf16(self.as_u16().iter().copied())
    }

    /// Transcodes valid UTF-16 to an owned Rust string.
    #[cfg(feature = "alloc")]
    pub fn try_to_string(&self) -> Result<String, FromUtf16Error> {
        String::from_utf16(self.as_u16())
    }

    /// Transcodes UTF-16, replacing unpaired surrogates with U+FFFD.
    #[cfg(feature = "alloc")]
    pub fn to_string_lossy(&self) -> String {
        String::from_utf16_lossy(self.as_u16())
    }
}

impl<'a> CxxU32StringView<'a> {
    /// Checks each code unit for Unicode scalar validity without allocating.
    pub fn decode_utf32(&self) -> impl Iterator<Item = Result<char, CharTryFromError>> + 'a {
        self.as_units().iter().map(|unit| char::try_from(unit.0))
    }

    /// Transcodes valid UTF-32 to an owned Rust string.
    #[cfg(feature = "alloc")]
    pub fn try_to_string(&self) -> Result<String, CharTryFromError> {
        self.decode_utf32().collect()
    }

    /// Transcodes UTF-32, replacing non-scalar values with U+FFFD.
    #[cfg(feature = "alloc")]
    pub fn to_string_lossy(&self) -> String {
        self.decode_utf32()
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }
}
