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

use crate::syntax::NamedType;
use crate::syntax::qualified::QualifiedName;
use crate::syntax::template::{self, TemplateArg};
use proc_macro2::Ident;
use syn::parse::{Parse, ParseStream, Result};
use syn::{Error, LitStr, Meta, Token};

// Only qualified paths name codecs. Native arguments are bridge names and
// use exactly the grammar and resolver of a named template instance.
#[derive(Eq, PartialEq, Hash)]
pub(crate) struct Codec {
    pub path: Vec<Ident>,
    pub args: Vec<CodecArg>,
}

#[derive(Eq, PartialEq, Hash)]
pub(crate) enum CodecArg {
    Codec(Codec),
    Native(TemplateArg),
}

#[derive(Eq, PartialEq, Hash)]
pub(crate) struct NativeReturn {
    /// The type that the C++ function returns, by its name in the bridge.
    /// Absent when the native type is only named by `Codec::Native`.
    pub native: Option<NamedType>,
    /// The codec that turns that value into the bridge's return type, by its
    /// C++ name. It provides `Native`, `Repr` and `static Repr lower(Native)`.
    pub codec: Codec,
}

#[derive(Eq, PartialEq, Hash)]
pub(crate) struct NativeArg {
    /// The Rust name of the argument being converted.
    pub name: Ident,
    /// The type that the C++ function takes, by its name in the bridge.
    /// Absent when the native type is only named by `Codec::Native`.
    pub native: Option<NamedType>,
    /// The codec that turns the bridge argument into that type, by its C++
    /// name. Ordinary codecs provide `lift`; scoped ones use `prepare` and `view`.
    pub codec: Codec,
    scoped: bool,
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
        let codec: Codec = input.parse()?;
        if input.peek(Token![,]) && input.peek2(kw::scoped) {
            input.parse::<Token![,]>()?;
            return Err(input.error("`scoped` is only supported on #[cxx_arg]"));
        }
        if !codec.args.is_empty() {
            input.parse::<Option<Token![,]>>()?;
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
        let codec: Codec = input.parse()?;
        let scoped = if input.parse::<Option<Token![,]>>()?.is_some()
            && (codec.args.is_empty() || !input.is_empty())
        {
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

impl Parse for Codec {
    fn parse(input: ParseStream) -> Result<Self> {
        // Quoted names retain the old, path-only grammar. Never interpolate
        // literal contents or arbitrary Rust expressions into the shim.
        let quoted = input.peek(LitStr);
        let path = QualifiedName::parse_quoted_or_unquoted(input)?;
        let mut remaining = template::MAX_PARSE_ARGS;
        Self::parse_path(input, path, quoted, 1, &mut remaining)
    }
}

impl Codec {
    pub fn ident(&self) -> &Ident {
        self.path.last().unwrap()
    }

    #[cfg(not(proc_macro))]
    pub fn to_fully_qualified(&self, types: &crate::syntax::Types) -> String {
        types.codecs.get(self).unwrap().to_fully_qualified()
    }

    fn parse_path(
        input: ParseStream,
        path: QualifiedName,
        quoted: bool,
        depth: u32,
        remaining: &mut usize,
    ) -> Result<Self> {
        let path = path.segments;
        let Some(name) = path.last() else {
            return Err(input.error(r#"expected the name of a codec, like "demo::NodeCodec""#));
        };
        if path.len() < 2 {
            return Err(Error::new_spanned(
                name,
                r#"expected a qualified codec name, like "demo::NodeCodec""#,
            ));
        }
        let mut args = Vec::new();
        if !quoted && input.peek(Token![<]) {
            args = template::parse_args(input, depth, remaining, |input, depth, remaining| {
                if input.peek(Token![::]) || input.peek2(Token![::]) {
                    let path = QualifiedName::parse_unquoted(input)?;
                    Self::parse_path(input, path, false, depth, remaining).map(CodecArg::Codec)
                } else {
                    template::parse_arg(input, depth, remaining).map(CodecArg::Native)
                }
            })?;
            if args.is_empty() {
                return Err(Error::new_spanned(
                    name,
                    "expected a codec template argument",
                ));
            }
        }
        Ok(Codec { path, args })
    }
}
