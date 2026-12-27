#[macro_use]
mod assert;

// Keep the list of precompiled specializations in sync with FOR_EACH_CODE_UNIT.
macro_rules! for_each_code_unit {
    ($op:ident) => {
        #[cfg(feature = "c++20")]
        $op!(CxxChar8, "cxxbridge1$ext$2$char8");
        $op!(CxxChar16, "cxxbridge1$ext$2$char16");
        $op!(CxxChar32, "cxxbridge1$ext$2$char32");
        $op!(CxxWChar, "cxxbridge1$ext$2$wchar");
    };
}

// The legacy CxxString specialization keeps its original symbol names.
macro_rules! for_each_native_string {
    ($op:ident) => {
        #[cfg(feature = "c++20")]
        $op!(CxxU8String, "cxxbridge1$ext$2$u8string");
        $op!(CxxU16String, "cxxbridge1$ext$2$u16string");
        $op!(CxxU32String, "cxxbridge1$ext$2$u32string");
        $op!(CxxWString, "cxxbridge1$ext$2$wstring");
    };
}
