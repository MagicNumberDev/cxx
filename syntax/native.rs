// Functions whose C++ signature differs from the bridge's signature:
//
//     #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
//     fn lookup(id: u32) -> Result<SharedPtr<Node>>;
//
//     #[cxx_arg(name = "node", native = NodeHandle, via = "demo::NodeCodec")]
//     fn save(node: SharedPtr<Node>) -> Result<()>;
//
// The C++ function keeps its own signature, `NodeHandle lookup(u32)` and
// `void save(NodeHandle)`. The generated shim calls it through a pointer to
// that signature. The codec's `lower` turns the native return value into the
// bridge's return type, and its `lift` turns a bridge argument into the native
// argument type. An explicit trailing `scoped` on cxx_arg selects prepare/view
// instead of lift. Neither the Rust side nor the ABI gets to see the native
// type; only the C++ side of the bridge does.

use crate::syntax::namespace::Namespace;
use crate::syntax::qualified::QualifiedName;
use crate::syntax::{ForeignName, NamedType, Pair};
use proc_macro2::Ident;
use std::hash::{Hash, Hasher};
use syn::parse::{Parse, ParseStream, Result};
use syn::{Error, LitStr, Meta, Token};

pub(crate) struct NativeReturn {
    /// The type that the C++ function returns, by its name in the bridge.
    /// Absent when the native type is only named by `Codec::Native`.
    pub native: Option<NamedType>,
    /// The codec that turns that value into the bridge's return type, by its
    /// C++ name. It provides `Native`, `Repr` and `static Repr lower(Native)`.
    pub codec: Pair,
}

impl PartialEq for NativeReturn {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
            && self.codec.to_fully_qualified() == other.codec.to_fully_qualified()
    }
}

impl Eq for NativeReturn {}

impl Hash for NativeReturn {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.native.hash(state);
        self.codec.to_fully_qualified().hash(state);
    }
}

pub(crate) struct NativeArg {
    /// The Rust name of the argument being converted.
    pub name: Ident,
    /// The type that the C++ function takes, by its name in the bridge.
    /// Absent when the native type is only named by `Codec::Native`.
    pub native: Option<NamedType>,
    /// The codec that turns the bridge argument into that type, by its C++
    /// name. Ordinary codecs provide `lift`; scoped ones use `prepare` and `view`.
    pub codec: Pair,
    scoped: bool,
}

impl PartialEq for NativeArg {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.scoped == other.scoped
            && self.native == other.native
            && self.codec.to_fully_qualified() == other.codec.to_fully_qualified()
    }
}

impl Eq for NativeArg {}

impl Hash for NativeArg {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name.hash(state);
        self.scoped.hash(state);
        self.native.hash(state);
        self.codec.to_fully_qualified().hash(state);
    }
}

mod kw {
    syn::custom_keyword!(name);
    syn::custom_keyword!(native);
    syn::custom_keyword!(via);
    syn::custom_keyword!(scoped);
}

impl NativeReturn {
    pub(crate) fn parse_attribute(meta: &Meta) -> Result<Self> {
        match meta {
            Meta::List(meta) => meta.parse_args::<Self>(),
            _ => Err(Error::new_spanned(
                meta,
                "expected `native = Type, via = \"path::Codec\"`, or `via = \"path::Codec\"`, like \
                 #[cxx_return(native = NodeHandle, via = \"demo::NodeCodec\")]",
            )),
        }
    }
}

impl Parse for NativeReturn {
    fn parse(input: ParseStream) -> Result<Self> {
        let native = if input.peek(kw::native) {
            input.parse::<kw::native>()?;
            input.parse::<Token![=]>()?;
            let native: Ident = input.parse()?;
            input.parse::<Token![,]>()?;
            Some(NamedType::new(native))
        } else {
            None
        };
        input.parse::<kw::via>()?;
        input.parse::<Token![=]>()?;
        let codec = parse_codec(input)?;
        if input.peek(Token![,]) && input.peek2(kw::scoped) {
            input.parse::<Token![,]>()?;
            return Err(input.error("`scoped` is only supported on #[cxx_arg]"));
        }
        Ok(NativeReturn { native, codec })
    }
}

impl NativeArg {
    /// Protocol selection is explicit and independent of the codec name.
    pub(crate) fn is_scoped_codec(&self) -> bool {
        self.scoped
    }

    pub(crate) fn parse_attribute(meta: &Meta) -> Result<Self> {
        match meta {
            Meta::List(meta) => meta.parse_args::<Self>(),
            _ => Err(Error::new_spanned(
                meta,
                "expected `name = \"arg\", native = Type, via = \"path::Codec\"`, or \
                 `name = \"arg\", via = \"path::Codec\"` for a callback argument, like \
                 #[cxx_arg(name = \"node\", native = NodeHandle, via = \"demo::NodeCodec\")]",
            )),
        }
    }
}

impl Parse for NativeArg {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<kw::name>()?;
        input.parse::<Token![=]>()?;
        let name = if input.peek(LitStr) {
            let lit: LitStr = input.parse()?;
            if lit.value() == "self" {
                return Err(Error::new_spanned(
                    &lit,
                    "#[cxx_arg] cannot convert the receiver",
                ));
            }
            lit.parse::<Ident>()
                .map_err(|_| Error::new_spanned(&lit, "expected an argument name"))?
        } else {
            if input.peek(Token![self]) {
                return Err(input.error("#[cxx_arg] cannot convert the receiver"));
            }
            input.parse::<Ident>()?
        };
        input.parse::<Token![,]>()?;
        let native = if input.peek(kw::native) {
            input.parse::<kw::native>()?;
            input.parse::<Token![=]>()?;
            let native: Ident = input.parse()?;
            input.parse::<Token![,]>()?;
            Some(NamedType::new(native))
        } else {
            None
        };
        input.parse::<kw::via>()?;
        input.parse::<Token![=]>()?;
        let codec = parse_codec(input)?;
        let scoped = if input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
            input.parse::<kw::scoped>()?;
            if input.peek(Token![=]) {
                return Err(input.error("`scoped` is a flag and takes no value"));
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
                if input.peek(kw::scoped) {
                    return Err(input.error("duplicate `scoped` flag"));
                }
            }
            true
        } else {
            false
        };
        Ok(NativeArg {
            name,
            native,
            codec,
            scoped,
        })
    }
}

// Only a name is taken, so that no C++ beyond the call of `lower` or `lift`
// can be smuggled in through the attribute.
fn parse_codec(input: ParseStream) -> Result<Pair> {
    let path = QualifiedName::parse_quoted_or_unquoted(input)?;
    let (codec, namespace) = path
        .segments
        .split_last()
        .ok_or_else(|| input.error("expected the name of a codec, like \"demo::NodeCodec\""))?;
    if namespace.is_empty() {
        return Err(Error::new_spanned(
            codec,
            "expected a qualified codec name, like \"demo::NodeCodec\"",
        ));
    }
    let namespace = Namespace::from_iter(namespace);
    let cxx = ForeignName::parse(&codec.to_string(), codec.span())?;
    Ok(Pair {
        namespace,
        cxx,
        rust: codec.clone(),
    })
}
