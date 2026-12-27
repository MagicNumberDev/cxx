//! Generic constructors whose arguments are ordered. Rust values may need a
//! different representation in the shim from the one in their public API.
use crate::syntax::Type;
use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, quote_spanned};

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(crate) enum Kind {
    Option,
}

#[derive(Eq, PartialEq, Hash)]
pub(crate) struct Application {
    pub name: Ident,
    pub kind: Kind,
    pub args: Vec<Type>,
}

impl Kind {
    pub fn parse(name: &Ident) -> Option<(Self, usize)> {
        Some(match name.to_string().as_str() {
            "Option" => (Self::Option, 1),
            _ => return None,
        })
    }

    #[cfg(not(proc_macro))]
    pub fn cpp(self) -> &'static str {
        match self {
            Self::Option => "::rust::Option",
        }
    }
}

impl ToTokens for Application {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let span = self.name.span();
        let args = &self.args;
        let path = match self.kind {
            Kind::Option => quote_spanned!(span=> ::cxx::core::option::Option),
        };
        tokens.extend(quote_spanned!(span=> #path<#(#args),*>));
    }
}
