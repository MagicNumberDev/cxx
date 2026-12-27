use crate::syntax::Type;
use proc_macro2::Ident;
use std::fmt::{self, Display};

#[derive(Copy, Clone, PartialEq)]
pub(crate) enum Atom {
    Bool,
    Char(CharKind),
    U8,
    U16,
    U32,
    U64,
    Usize,
    I8,
    I16,
    I32,
    I64,
    Isize,
    F32,
    F64,
    CxxString(CharKind),
    StringView(CharKind),
    RustString,
}

// Code units have distinct C++ overloads and template identities even when
// their Rust storage has the same width as an integer.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum CharKind {
    Narrow,
    Utf8,
    Utf16,
    Utf32,
    Wide,
}

impl CharKind {
    pub fn string(self) -> &'static str {
        match self {
            Self::Narrow => "::std::string",
            Self::Utf8 => "::std::u8string",
            Self::Utf16 => "::std::u16string",
            Self::Utf32 => "::std::u32string",
            Self::Wide => "::std::wstring",
        }
    }

    pub fn view(self) -> &'static str {
        match self {
            Self::Narrow => "::std::string_view",
            Self::Utf8 => "::std::u8string_view",
            Self::Utf16 => "::std::u16string_view",
            Self::Utf32 => "::std::u32string_view",
            Self::Wide => "::std::wstring_view",
        }
    }

    pub fn cpp(self) -> &'static str {
        match self {
            Self::Narrow => "char",
            Self::Utf8 => "char8_t",
            Self::Utf16 => "char16_t",
            Self::Utf32 => "char32_t",
            Self::Wide => "wchar_t",
        }
    }

    #[cfg(not(proc_macro))]
    pub fn from_string(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.string().trim_start_matches("::") == name)
    }

    const ALL: [Self; 5] = [
        Self::Narrow,
        Self::Utf8,
        Self::Utf16,
        Self::Utf32,
        Self::Wide,
    ];

    pub fn from_cpp(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.cpp() == name)
    }
}

impl Atom {
    pub(crate) fn from(ident: &Ident) -> Option<Self> {
        Self::from_str(ident.to_string().as_str())
    }

    pub(crate) fn from_str(s: &str) -> Option<Self> {
        use self::Atom::*;
        match s {
            "bool" => Some(Bool),
            "c_char" => Some(Char(CharKind::Narrow)),
            "CxxChar8" => Some(Char(CharKind::Utf8)),
            "CxxChar16" => Some(Char(CharKind::Utf16)),
            "CxxChar32" => Some(Char(CharKind::Utf32)),
            "CxxWChar" => Some(Char(CharKind::Wide)),
            "u8" => Some(U8),
            "u16" => Some(U16),
            "u32" => Some(U32),
            "u64" => Some(U64),
            "usize" => Some(Usize),
            "i8" => Some(I8),
            "i16" => Some(I16),
            "i32" => Some(I32),
            "i64" => Some(I64),
            "isize" => Some(Isize),
            "f32" => Some(F32),
            "f64" => Some(F64),
            "CxxString" => Some(CxxString(CharKind::Narrow)),
            "CxxU8String" => Some(CxxString(CharKind::Utf8)),
            "CxxU16String" => Some(CxxString(CharKind::Utf16)),
            "CxxU32String" => Some(CxxString(CharKind::Utf32)),
            "CxxWString" => Some(CxxString(CharKind::Wide)),
            "CxxStringView" => Some(StringView(CharKind::Narrow)),
            "CxxU8StringView" => Some(StringView(CharKind::Utf8)),
            "CxxU16StringView" => Some(StringView(CharKind::Utf16)),
            "CxxU32StringView" => Some(StringView(CharKind::Utf32)),
            "CxxWStringView" => Some(StringView(CharKind::Wide)),
            "String" => Some(RustString),
            _ => None,
        }
    }
}

impl Display for Atom {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(self.as_ref())
    }
}

impl AsRef<str> for Atom {
    fn as_ref(&self) -> &str {
        use self::Atom::*;
        match self {
            Bool => "bool",
            Char(CharKind::Narrow) => "c_char",
            Char(CharKind::Utf8) => "CxxChar8",
            Char(CharKind::Utf16) => "CxxChar16",
            Char(CharKind::Utf32) => "CxxChar32",
            Char(CharKind::Wide) => "CxxWChar",
            U8 => "u8",
            U16 => "u16",
            U32 => "u32",
            U64 => "u64",
            Usize => "usize",
            I8 => "i8",
            I16 => "i16",
            I32 => "i32",
            I64 => "i64",
            Isize => "isize",
            F32 => "f32",
            F64 => "f64",
            CxxString(CharKind::Narrow) => "CxxString",
            CxxString(CharKind::Utf8) => "CxxU8String",
            CxxString(CharKind::Utf16) => "CxxU16String",
            CxxString(CharKind::Utf32) => "CxxU32String",
            CxxString(CharKind::Wide) => "CxxWString",
            StringView(CharKind::Narrow) => "CxxStringView",
            StringView(CharKind::Utf8) => "CxxU8StringView",
            StringView(CharKind::Utf16) => "CxxU16StringView",
            StringView(CharKind::Utf32) => "CxxU32StringView",
            StringView(CharKind::Wide) => "CxxWStringView",
            RustString => "String",
        }
    }
}

impl Type {
    pub(crate) fn string_view(&self) -> Option<CharKind> {
        if let Type::Ident(ident) = self
            && let Some(Atom::StringView(kind)) = Atom::from(&ident.rust)
        {
            return Some(kind);
        }
        None
    }
}

impl PartialEq<Atom> for Type {
    fn eq(&self, atom: &Atom) -> bool {
        match self {
            Type::Ident(ident) => ident.rust == atom,
            _ => false,
        }
    }
}

impl PartialEq<Atom> for &Ident {
    fn eq(&self, atom: &Atom) -> bool {
        *self == atom
    }
}

impl PartialEq<Atom> for &Type {
    fn eq(&self, atom: &Atom) -> bool {
        *self == atom
    }
}
