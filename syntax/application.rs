//! Generic constructors whose arguments are ordered. Rust values may need a
//! different representation in the shim from the one in their public API.
use crate::syntax::Type;
use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, quote_spanned};

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(crate) enum Kind {
    Option,
    Result,
    Arc,
    Weak,
    VecDeque,
    LinkedList,
    CxxExpected,
    CxxDeque,
    CxxList,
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

// Argument requirements describe the representation at a single edge of
// the type tree. Identity and operation selection are independent of these.
pub(crate) enum Argument {
    NativeObject,
    RustObject,
    OwnedValue { allow_unit: bool },
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(crate) enum Constructor {
    RustBox,
    RustVec,
    UniquePtr,
    SharedPtr,
    WeakPtr,
    CxxVector,
    CxxOptional,
    CxxBasicString,
    Application(Kind),
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(crate) enum BuiltinOwner {
    Vector,
    Optional,
}

#[derive(Eq, PartialEq, Hash)]
pub(crate) struct Application {
    pub name: Ident,
    pub kind: Kind,
    pub args: Vec<Type>,
    pub extent: Option<usize>,
}

impl Constructor {
    pub(crate) fn from_name(name: &Ident) -> Option<Self> {
        let text = name.to_string();
        Some(match text.as_str() {
            "Box" => Self::RustBox,
            "Vec" => Self::RustVec,
            "UniquePtr" => Self::UniquePtr,
            "SharedPtr" => Self::SharedPtr,
            "WeakPtr" => Self::WeakPtr,
            "CxxVector" => Self::CxxVector,
            "CxxOptional" => Self::CxxOptional,
            "CxxBasicString" => Self::CxxBasicString,
            _ => return Kind::parse(name, 0).map(|(kind, _)| Self::Application(kind)),
        })
    }

    pub(crate) fn cpp(self) -> &'static str {
        match self {
            Self::RustBox => "::rust::Box",
            Self::RustVec => "::rust::Vec",
            Self::UniquePtr => "::std::unique_ptr",
            Self::SharedPtr => "::std::shared_ptr",
            Self::WeakPtr => "::std::weak_ptr",
            Self::CxxVector => "::std::vector",
            Self::CxxOptional => "::std::optional",
            Self::CxxBasicString => "::std::basic_string",
            Self::Application(kind) => kind.cpp(),
        }
    }

    pub(crate) fn native_cpp(self) -> Option<&'static str> {
        match self {
            Self::RustBox | Self::RustVec => None,
            Self::Application(kind) if !kind.native() => None,
            _ => Some(self.cpp()),
        }
    }

    pub(crate) fn owns_value(self) -> bool {
        match self {
            Self::RustBox | Self::RustVec | Self::UniquePtr | Self::SharedPtr | Self::WeakPtr => {
                true
            }
            Self::Application(kind) => kind.value(),
            Self::CxxVector | Self::CxxOptional | Self::CxxBasicString => false,
        }
    }

    pub(crate) fn builtin_owner(self) -> Option<BuiltinOwner> {
        match self {
            Self::CxxVector => Some(BuiltinOwner::Vector),
            Self::CxxOptional => Some(BuiltinOwner::Optional),
            _ => None,
        }
    }

    pub(crate) fn adopts_builtin_owner(self) -> bool {
        matches!(self, Self::UniquePtr)
    }

    pub(crate) fn has_legacy_vector_ops(self) -> bool {
        matches!(self, Self::CxxVector)
    }

    pub(crate) fn inner(self, ty: &Type) -> Option<&Type> {
        match (self, ty) {
            (Self::CxxVector, Type::CxxVector(inner))
            | (Self::CxxOptional, Type::CxxOptional(inner)) => Some(&inner.inner),
            _ => None,
        }
    }
}

impl BuiltinOwner {
    pub(crate) fn applies(self, inner: &Type, is_instance: impl Fn(&Ident) -> bool) -> bool {
        match self {
            Self::Vector => matches!(inner, Type::Ident(id) if !is_instance(&id.rust)),
            Self::Optional => inner.is_atom(),
        }
    }
}

impl Kind {
    pub fn parse(name: &Ident, supplied: usize) -> Option<(Self, usize)> {
        Some(match name.to_string().as_str() {
            "Option" => (Self::Option, 1),
            "Result" => (Self::Result, 2),
            "Arc" => (Self::Arc, 1),
            "Weak" => (Self::Weak, 1),
            "VecDeque" => (Self::VecDeque, 1),
            "LinkedList" => (Self::LinkedList, 1),
            "CxxExpected" => (Self::CxxExpected, 2),
            "CxxDeque" => (Self::CxxDeque, 1),
            "CxxList" => (Self::CxxList, 1),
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
        !self.rust_container() && !self.value()
    }

    pub fn value(self) -> bool {
        matches!(self, Self::Option | Self::Result | Self::Arc | Self::Weak)
    }

    pub fn argument(self) -> Argument {
        match self {
            Self::Option | Self::Result => Argument::OwnedValue {
                allow_unit: self == Self::Result,
            },
            _ if self.native() => Argument::NativeObject,
            _ => Argument::RustObject,
        }
    }

    pub fn sequence(self) -> bool {
        matches!(
            self,
            Self::VecDeque | Self::LinkedList | Self::CxxDeque | Self::CxxList
        )
    }

    pub fn rust_container(self) -> bool {
        matches!(
            self,
            Self::BTreeMap
                | Self::HashMap
                | Self::BTreeSet
                | Self::HashSet
                | Self::RustTuple
                | Self::VecDeque
                | Self::LinkedList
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
            (Self::CxxExpected, "expected"),
            (Self::CxxDeque, "deque"),
            (Self::CxxList, "list"),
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
            Self::Result => "::rust::Result",
            Self::Arc => "::rust::Arc",
            Self::Weak => "::rust::Weak",
            Self::VecDeque => "::rust::VecDeque",
            Self::LinkedList => "::rust::LinkedList",
            Self::CxxExpected => "::std::expected",
            Self::CxxDeque => "::std::deque",
            Self::CxxList => "::std::list",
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
            Kind::Result => quote_spanned!(span=> ::cxx::core::result::Result),
            Kind::Arc | Kind::Weak => quote_spanned!(span=> ::cxx::alloc::sync::#name),
            Kind::VecDeque | Kind::LinkedList | Kind::BTreeMap | Kind::BTreeSet => {
                quote_spanned!(span=> ::cxx::alloc::collections::#name)
            }
            Kind::HashMap | Kind::HashSet => quote_spanned!(span=> ::cxx::std::collections::#name),
            Kind::Option => quote_spanned!(span=> ::cxx::core::option::Option),
            _ => quote_spanned!(span=> ::cxx::#name),
        };
        tokens.extend(quote_spanned!(span=> #path<#(#args),*>));
    }
}
