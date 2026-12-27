//! Generic constructors whose arguments are ordered. Rust values may need a
//! different representation in the shim from the one in their public API.
use crate::syntax::Type;
use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, quote_spanned};

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(crate) enum Kind {
    Option,
    BTreeSet,
    HashSet,
    RustTuple,
    CxxSet,
    CxxUnorderedSet,
    CxxPair,
    CxxTuple,
    CxxVariant,
    CxxArray,
    BTreeMap,
    HashMap,
    CxxMap,
    CxxUnorderedMap,
}

#[derive(Eq, PartialEq, Hash)]
pub(crate) struct Application {
    pub name: Ident,
    pub kind: Kind,
    pub args: Vec<Type>,
    pub extent: Option<usize>,
}

impl Kind {
    pub fn parse(name: &Ident, supplied: usize) -> Option<(Self, usize)> {
        Some(match name.to_string().as_str() {
            "Option" => (Self::Option, 1),
            "BTreeSet" => (Self::BTreeSet, 1),
            "HashSet" => (Self::HashSet, 1),
            "CxxSet" => (Self::CxxSet, 1),
            "CxxUnorderedSet" => (Self::CxxUnorderedSet, 1),
            "CxxPair" => (Self::CxxPair, 2),
            "CxxArray" => (Self::CxxArray, 2),
            "CxxTuple" => (Self::CxxTuple, supplied.max(1)),
            "CxxVariant" => (Self::CxxVariant, supplied.max(1)),
            "BTreeMap" => (Self::BTreeMap, 2),
            "HashMap" => (Self::HashMap, 2),
            "CxxMap" => (Self::CxxMap, 2),
            "CxxUnorderedMap" => (Self::CxxUnorderedMap, 2),
            _ => return None,
        })
    }

    pub fn native(self) -> bool {
        !self.rust_container() && self != Self::Option
    }

    pub fn rust_container(self) -> bool {
        matches!(
            self,
            Self::BTreeMap | Self::HashMap | Self::BTreeSet | Self::HashSet | Self::RustTuple
        )
    }

    pub fn set(self) -> bool {
        matches!(
            self,
            Self::CxxSet | Self::CxxUnorderedSet | Self::BTreeSet | Self::HashSet
        )
    }

    pub fn lookup(self) -> bool {
        self.set()
            || matches!(
                self,
                Self::CxxMap | Self::CxxUnorderedMap | Self::BTreeMap | Self::HashMap
            )
    }

    #[cfg(not(proc_macro))]
    pub fn header(path: &str) -> Option<&'static str> {
        // A named instance and its built-in spelling need the same headers.
        [
            (Self::CxxSet, "set"),
            (Self::CxxUnorderedSet, "unordered_set"),
            (Self::CxxPair, "utility"),
            (Self::CxxArray, "array"),
            (Self::CxxTuple, "tuple"),
            (Self::CxxVariant, "variant"),
            (Self::CxxMap, "map"),
            (Self::CxxUnorderedMap, "unordered_map"),
        ]
        .into_iter()
        .find_map(|(kind, header)| {
            (kind.cpp().trim_start_matches("::") == path.trim_start_matches("::")).then_some(header)
        })
    }

    pub fn cpp(self) -> &'static str {
        match self {
            Self::Option => "::rust::Option",
            Self::BTreeSet => "::rust::BTreeSet",
            Self::HashSet => "::rust::HashSet",
            Self::RustTuple => "::rust::Tuple",
            Self::CxxSet => "::std::set",
            Self::CxxUnorderedSet => "::std::unordered_set",
            Self::CxxPair => "::std::pair",
            Self::CxxTuple => "::std::tuple",
            Self::CxxArray => "::std::array",
            Self::CxxVariant => "::std::variant",
            Self::BTreeMap => "::rust::BTreeMap",
            Self::HashMap => "::rust::HashMap",
            Self::CxxMap => "::std::map",
            Self::CxxUnorderedMap => "::std::unordered_map",
        }
    }
}

impl ToTokens for Application {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let span = self.name.span();
        let args = &self.args;
        let name = &self.name;
        let path = match self.kind {
            Kind::RustTuple => return tokens.extend(quote_spanned!(span=> (#(#args,)*))),
            Kind::CxxTuple | Kind::CxxVariant => {
                return tokens.extend(quote_spanned!(span=> ::cxx::#name<(#(#args,)*)>));
            }
            Kind::CxxArray => {
                let extent = self.extent.unwrap();
                return tokens.extend(quote_spanned!(span=> ::cxx::#name<#(#args,)* #extent>));
            }
            Kind::BTreeMap | Kind::BTreeSet => {
                quote_spanned!(span=> ::cxx::alloc::collections::#name)
            }
            Kind::HashMap | Kind::HashSet => quote_spanned!(span=> ::cxx::std::collections::#name),
            Kind::Option => quote_spanned!(span=> ::cxx::core::option::Option),
            _ => quote_spanned!(span=> ::cxx::#name),
        };
        tokens.extend(quote_spanned!(span=> #path<#(#args),*>));
    }
}
