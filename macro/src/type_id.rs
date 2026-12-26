use crate::syntax::qualified::QualifiedName;
use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote};
use syn::ext::IdentExt;

pub(crate) enum Crate {
    Cxx,
    DollarCrate(TokenTree),
}

impl ToTokens for Crate {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Crate::Cxx => tokens.extend(quote!(::cxx)),
            Crate::DollarCrate(krate) => krate.to_tokens(tokens),
        }
    }
}

// "folly::File" => `(f, o, l, l, y, (), F, i, l, e)`
pub(crate) fn expand(krate: Crate, arg: QualifiedName) -> TokenStream {
    let mut ids = Vec::new();

    for word in arg.segments {
        if !ids.is_empty() {
            ids.push(quote!(()));
        }
        for ch in word.unraw().to_string().chars() {
            ids.push(match ch {
                'A'..='Z' | 'a'..='z' => {
                    let t = format_ident!("{}", ch);
                    quote!(#krate::#t)
                }
                '0'..='9' | '_' => {
                    let t = format_ident!("_{}", ch);
                    quote!(#krate::#t)
                }
                _ => quote!([(); #ch as _]),
            });
        }
    }

    quote! { (#(#ids,)*) }
}

// "demo::Handle<demo::Node>" =>
//     `((d, e, m, o, (), H, a, n, d, l, e), [(); 1], ((d, e, m, o, (), N, o, d, e),))`
//
// The template's name, the number of arguments and one entry per argument make
// up the identity of an instance. No name has that shape, so an instance can
// never be mistaken for a plain type or for an instance of anything else.
pub(crate) fn expand_instance(template: TokenStream, args: Vec<TokenStream>) -> TokenStream {
    let arity = args.len();
    quote! { (#template, [(); #arity], (#(#args,)*)) }
}

// A named type in template argument position, told apart from a nested
// instance by its single element.
pub(crate) fn expand_argument(named: TokenStream) -> TokenStream {
    quote! { (#named,) }
}
