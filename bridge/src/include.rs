use crate::bridge::out::{Content, OutFile};
use crate::syntax::atom::CharKind;
use crate::syntax::{self, IncludeKind};
use std::collections::BTreeSet;
use std::ops::{Deref, DerefMut};

/// The complete contents of the "rust/cxx.h" header.
pub static HEADER: &str = include_str!("include/cxx.h");

/// A header to #include.
///
/// The cxxbridge tool does not parse or even require the given paths to exist;
/// they simply go into the generated C++ code as #include lines.
#[derive(Clone, PartialEq, Debug)]
pub struct Include {
    /// The header's path, not including the enclosing quotation marks or angle
    /// brackets.
    pub path: String,
    /// Whether to emit `#include "path"` or `#include <path>`.
    pub kind: IncludeKind,
}

#[derive(Default, PartialEq)]
pub(crate) struct Includes<'a> {
    pub custom: Vec<Include>,
    pub native_headers: BTreeSet<&'static str>,
    pub algorithm: bool,
    pub array: bool,
    pub cassert: bool,
    pub cstddef: bool,
    pub cstdint: bool,
    pub cstring: bool,
    pub code_units: BTreeSet<CharKind>,
    pub exception: bool,
    pub functional: bool,
    pub initializer_list: bool,
    pub iterator: bool,
    pub limits: bool,
    pub memory: bool,
    pub new: bool,
    pub optional: bool,
    pub optional_ref: bool,
    pub span: bool,
    pub ranges: bool,
    pub stdexcept: bool,
    pub string: bool,
    pub string_view: bool,
    pub native_view: bool,
    pub type_traits: bool,
    pub utility: bool,
    pub vector: bool,
    pub basetsd: bool,
    pub sys_types: bool,
    pub content: Content<'a>,
}

impl<'a> Includes<'a> {
    pub(crate) fn code_unit(&mut self, kind: CharKind) {
        if kind != CharKind::Narrow {
            self.code_units.insert(kind);
            self.cstdint = true;
            self.type_traits = true;
        }
    }

    pub(crate) fn new() -> Self {
        Includes::default()
    }

    pub(crate) fn insert(&mut self, include: impl Into<Include>) {
        self.custom.push(include.into());
    }

    pub(crate) fn has_cxx_header(&self) -> bool {
        self.custom
            .iter()
            .any(|header| header.path == "rust/cxx.h" || header.path == "rust\\cxx.h")
    }
}

pub(super) fn write(out: &mut OutFile) {
    let header = out.header;
    let include = &mut out.include;
    let cxx_header = include.has_cxx_header();
    let out = &mut include.content;

    if header {
        writeln!(out, "#pragma once");
    }

    for include in &include.custom {
        match include.kind {
            IncludeKind::Quoted => {
                writeln!(out, "#include \"{}\"", include.path.escape_default());
            }
            IncludeKind::Bracketed => {
                writeln!(out, "#include <{}>", include.path);
            }
        }
    }

    let Includes {
        custom: _,
        ref native_headers,
        algorithm,
        array,
        cassert,
        cstddef,
        cstdint,
        cstring,
        ref code_units,
        exception,
        functional,
        initializer_list,
        iterator,
        limits,
        memory,
        new,
        optional,
        optional_ref,
        span,
        ranges,
        stdexcept,
        string,
        string_view,
        native_view,
        type_traits,
        utility,
        vector,
        basetsd,
        sys_types,
        content: _,
    } = *include;

    for header in native_headers {
        if *header == "variant" {
            writeln!(
                out,
                "#if (defined(_MSVC_LANG) && _MSVC_LANG < 201703L) || (!defined(_MSVC_LANG) && __cplusplus < 201703L)"
            );
            writeln!(out, "#error \"CxxVariant requires C++17 or later\"");
            writeln!(out, "#endif");
        }
        if *header == "expected" {
            // The header may be present even in language modes before C++23.
            writeln!(
                out,
                "#if __cplusplus >= 202302L || (defined(_MSVC_LANG) && _MSVC_LANG >= 202302L)"
            );
            writeln!(out, "#ifdef __has_include");
            writeln!(out, "#if __has_include(<expected>)");
            writeln!(out, "#include <expected>");
            writeln!(out, "#endif");
            writeln!(out, "#endif");
            writeln!(out, "#endif");
            writeln!(
                out,
                "#if !defined(__cpp_lib_expected) || __cpp_lib_expected < 202202L"
            );
            writeln!(
                out,
                "#error \"CxxExpected requires C++23 and __cpp_lib_expected >= 202202L\""
            );
            writeln!(out, "#endif");
        } else {
            writeln!(out, "#include <{header}>");
        }
    }
    if algorithm && !cxx_header {
        writeln!(out, "#include <algorithm>");
    }
    if array && !cxx_header {
        writeln!(out, "#include <array>");
    }
    if cassert && !cxx_header {
        writeln!(out, "#include <cassert>");
    }
    if cstddef && !cxx_header {
        writeln!(out, "#include <cstddef>");
    }
    if cstdint && !cxx_header {
        writeln!(out, "#include <cstdint>");
    }
    if cstring {
        writeln!(out, "#include <cstring>");
    }
    if exception && !cxx_header {
        writeln!(out, "#include <exception>");
    }
    if functional {
        writeln!(out, "#include <functional>");
    }
    if initializer_list && !cxx_header {
        writeln!(out, "#include <initializer_list>");
    }
    if iterator && !cxx_header {
        writeln!(out, "#include <iterator>");
    }
    if limits {
        writeln!(out, "#include <limits>");
    }
    if memory {
        writeln!(out, "#include <memory>");
    }
    if span {
        writeln!(
            out,
            "#if (defined(_MSVC_LANG) && _MSVC_LANG < 202002L) || (!defined(_MSVC_LANG) && __cplusplus < 202002L)"
        );
        writeln!(out, "#error \"CxxSpan requires C++20 or later\"");
        writeln!(out, "#else");
        writeln!(out, "#include <span>");
        writeln!(out, "#endif");
    }
    if optional {
        writeln!(
            out,
            "#if (defined(_MSVC_LANG) && _MSVC_LANG < 201703L) || (!defined(_MSVC_LANG) && __cplusplus < 201703L)"
        );
        writeln!(out, "#error \"CxxOptional<T> requires C++17 or later\"");
        writeln!(out, "#else");
        writeln!(out, "#include <optional>");
        writeln!(out, "#endif");
    }
    if optional_ref {
        writeln!(
            out,
            "#if !defined(__cpp_lib_optional) || __cpp_lib_optional < 202506L"
        );
        writeln!(
            out,
            "#error \"optional references require __cpp_lib_optional >= 202506L\""
        );
        writeln!(out, "#endif");
    }
    if new && !cxx_header {
        writeln!(out, "#include <new>");
    }
    if stdexcept && !cxx_header {
        writeln!(out, "#include <stdexcept>");
    }
    if string && !cxx_header {
        writeln!(out, "#include <string>");
    }
    if type_traits && !cxx_header {
        writeln!(out, "#include <type_traits>");
    }
    if utility && !cxx_header {
        writeln!(out, "#include <utility>");
    }
    if vector && !cxx_header {
        writeln!(out, "#include <vector>");
    }
    if basetsd && !cxx_header {
        writeln!(out, "#if defined(_WIN32)");
        writeln!(out, "#include <basetsd.h>");
    }
    if sys_types && !cxx_header {
        if basetsd {
            writeln!(out, "#else");
        } else {
            writeln!(out, "#if not defined(_WIN32)");
        }
    }
    if sys_types && !cxx_header {
        writeln!(out, "#include <sys/types.h>");
    }
    if (basetsd || sys_types) && !cxx_header {
        writeln!(out, "#endif");
    }
    if native_view {
        writeln!(
            out,
            "#if (defined(_MSVC_LANG) && _MSVC_LANG < 201703L) || (!defined(_MSVC_LANG) && __cplusplus < 201703L)"
        );
        writeln!(out, "#error \"native string views require C++17 or later\"");
        writeln!(out, "#else");
        writeln!(out, "#include <string_view>");
        writeln!(out, "#endif");
    } else if string_view && !cxx_header {
        writeln!(out, "#if __cplusplus >= 201703L");
        writeln!(out, "#include <string_view>");
        writeln!(out, "#endif");
    }
    if ranges && !cxx_header {
        writeln!(out, "#if __cplusplus >= 202002L");
        writeln!(out, "#include <ranges>");
        writeln!(out, "#endif");
    }
    for kind in code_units {
        let unit = kind.cpp();
        let storage = match kind {
            CharKind::Narrow => continue,
            CharKind::Utf8 => {
                writeln!(out, "#if !defined(__cpp_char8_t)");
                writeln!(
                    out,
                    "#error \"CxxChar8 requires C++20 with native char8_t\""
                );
                writeln!(out, "#else");
                "uint8_t"
            }
            CharKind::Utf16 => "uint16_t",
            CharKind::Utf32 => "uint32_t",
            CharKind::Wide => {
                writeln!(out, "#ifdef _WIN32");
                writeln!(
                    out,
                    "static_assert(!::std::is_same<wchar_t, unsigned short>::value, \"CxxWChar requires native wchar_t\");"
                );
                write_unit_check(out, unit, "uint16_t");
                writeln!(out, "#else");
                "uint32_t"
            }
        };
        write_unit_check(out, unit, storage);
        if matches!(kind, CharKind::Utf8 | CharKind::Wide) {
            writeln!(out, "#endif");
        }
    }
}

fn write_unit_check(out: &mut Content, unit: &str, storage: &str) {
    writeln!(
        out,
        "static_assert(sizeof({unit}) == sizeof(::std::{storage}) && alignof({unit}) == alignof(::std::{storage}), \"incompatible {unit} representation\");"
    );
}

impl<'i, 'a> Extend<&'i Include> for Includes<'a> {
    fn extend<I: IntoIterator<Item = &'i Include>>(&mut self, iter: I) {
        self.custom.extend(iter.into_iter().cloned());
    }
}

impl From<&syntax::Include> for Include {
    fn from(include: &syntax::Include) -> Self {
        Include {
            path: include.path.clone(),
            kind: include.kind,
        }
    }
}

impl<'a> Deref for Includes<'a> {
    type Target = Content<'a>;

    fn deref(&self) -> &Self::Target {
        &self.content
    }
}

impl<'a> DerefMut for Includes<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.content
    }
}
