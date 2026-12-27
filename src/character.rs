//! Native character types. All bit patterns are valid code units.
use crate::{ExternType, kind, type_id};

macro_rules! code_unit {
    ($rust:ident, $cpp:literal, $storage:ty) => {
        #[doc = concat!("A C++ `", $cpp, "` code unit, without Unicode validation.")]
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
        pub struct $rust(pub $storage);

        // The bridge checks width and alignment against the target C++ ABI.
        unsafe impl ExternType for $rust {
            type Id = type_id!($cpp);
            type Kind = kind::Trivial;
        }
    };
}

code_unit!(CxxChar8, "char8_t", u8);
code_unit!(CxxChar16, "char16_t", u16);
code_unit!(CxxChar32, "char32_t", u32);
#[cfg(windows)]
code_unit!(CxxWChar, "wchar_t", u16);
#[cfg(not(windows))]
code_unit!(CxxWChar, "wchar_t", u32);
