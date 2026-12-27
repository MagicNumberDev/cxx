use crate::syntax::atom::Atom::*;
use crate::syntax::atom::CharKind;
use crate::syntax::{
    Array, Atom, Derive, Enum, EnumRepr, ExternFn, ExternType, Impl, Lifetimes, NamedType, Ptr,
    Ref, Signature, SliceRef, Struct, Ty1, Type, TypeAlias, Var,
};
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, quote_spanned};
use syn::{Token, token};

impl ToTokens for Type {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        match self {
            Type::Apply(a) => a.to_tokens(tokens),
            Type::Ident(ident) => {
                if ident.rust == Char(CharKind::Narrow) {
                    let span = ident.rust.span();
                    tokens.extend(quote_spanned!(span=> ::cxx::core::ffi::));
                } else if matches!(
                    Atom::from(&ident.rust),
                    Some(CxxString(_) | Char(_) | StringView(_))
                ) {
                    let span = ident.rust.span();
                    tokens.extend(quote_spanned!(span=> ::cxx::));
                } else if ident.rust == RustString {
                    let span = ident.rust.span();
                    tokens.extend(quote_spanned!(span=> ::cxx::alloc::string::));
                }
                ident.to_tokens(tokens);
            }
            Type::RustBox(ty)
            | Type::UniquePtr(ty)
            | Type::SharedPtr(ty)
            | Type::WeakPtr(ty)
            | Type::CxxVector(ty)
            | Type::CxxOptional(ty)
            | Type::RustVec(ty) => ty.to_tokens(tokens),
            Type::NativeRef(r) => {
                let name = &r.name;
                let lifetime = &r.lifetime;
                let inner = &r.inner;
                let capability = quote_spanned!(name.span()=> ::cxx::#name<#lifetime,#inner>);
                if r.optional {
                    tokens.extend(
                        quote_spanned!(name.span()=> ::cxx::core::option::Option<#capability>),
                    );
                } else {
                    tokens.extend(capability);
                }
            }
            Type::Ref(r) | Type::Str(r) => r.to_tokens(tokens),
            Type::Ptr(p) => p.to_tokens(tokens),
            Type::Array(a) => a.to_tokens(tokens),
            Type::Fn(f) => f.to_tokens(tokens),
            Type::Void(span) => tokens.extend(quote_spanned!(*span=> ())),
            Type::Span(r) => {
                let span = r.ampersand.span;
                tokens.extend(quote_spanned!(span=> ::cxx::CxxSpan<#r>));
            }
            Type::SliceRef(r) => r.to_tokens(tokens),
        }
    }
}

impl ToTokens for Var {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Var {
            cfg: _,
            doc: _,
            attrs: _,
            visibility: _,
            name,
            colon_token: _,
            ty,
        } = self;
        name.rust.to_tokens(tokens);
        Token![:](name.rust.span()).to_tokens(tokens);
        ty.to_tokens(tokens);
    }
}

impl ToTokens for Ty1 {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        // Refer to the target once. The bridge selects the concrete handle
        // and its coherence witness together, under the same target cfg.
        if self.pointer == crate::syntax::PointerMode::Tagged {
            let inner = &self.inner;
            let kind = self.pointer_kind();
            tokens.extend(quote_spanned!(self.name.span()=>
                <#inner as cxxbridgePointerTag<::cxx::memory::#kind, false>>::Handle
            ));
        } else {
            self.write_rust_type(tokens, &self.inner, self.inner.leaf());
        }
    }
}

impl Ty1 {
    // Signatures and trait implementations must use the same representation.
    // Only the caller knows whether to substitute declared lifetime parameters.
    pub(crate) fn write_rust_type(
        &self,
        tokens: &mut TokenStream,
        inner: &impl ToTokens,
        leaf: &impl ToTokens,
    ) {
        use crate::syntax::PointerMode;
        let span = self.name.span();
        if self.pointer == PointerMode::Borrowed {
            tokens.extend(quote_spanned!(span=> ::cxx::memory::PtrRef));
        } else {
            match self.name.to_string().as_str() {
                "Box" => tokens.extend(quote_spanned!(span=> ::cxx::alloc::boxed::)),
                "Vec" => tokens.extend(quote_spanned!(span=> ::cxx::alloc::vec::)),
                _ => tokens.extend(quote_spanned!(span=> ::cxx::)),
            }
            self.name.to_tokens(tokens);
        }
        self.langle.to_tokens(tokens);
        inner.to_tokens(tokens);
        if self.pointer == PointerMode::Borrowed {
            let kind = self.pointer_kind();
            tokens.extend(quote_spanned!(span=> , ::cxx::memory::#kind));
        }
        if self.pointer != PointerMode::Default {
            Token![,](span).to_tokens(tokens);
            if self.inner.leaf().native_application() {
                let kind = self.pointer_kind();
                let borrowed = self.pointer == PointerMode::Borrowed;
                tokens.extend(quote_spanned!(span=>
                    <#inner as cxxbridgePointerTag<::cxx::memory::#kind, #borrowed>>::Tag
                ));
            } else if self.inner.leaf().is_atom() {
                self.standard_marker().to_tokens(tokens);
            } else {
                leaf.to_tokens(tokens);
            }
        }
        self.rangle.to_tokens(tokens);
    }
}

impl ToTokens for Ref {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Ref {
            pinned: _,
            ampersand,
            lifetime,
            mutable: _,
            inner,
            pin_tokens,
            mutability,
        } = self;
        if let Some((pin, langle, _rangle)) = pin_tokens {
            tokens.extend(quote_spanned!(pin.span=> ::cxx::core::pin::Pin));
            langle.to_tokens(tokens);
        }
        ampersand.to_tokens(tokens);
        lifetime.to_tokens(tokens);
        mutability.to_tokens(tokens);
        inner.to_tokens(tokens);
        if let Some((_pin, _langle, rangle)) = pin_tokens {
            rangle.to_tokens(tokens);
        }
    }
}

impl ToTokens for Ptr {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Ptr {
            star,
            mutable: _,
            inner,
            mutability,
        } = self;
        star.to_tokens(tokens);
        mutability.to_tokens(tokens);
        inner.to_tokens(tokens);
    }
}

impl ToTokens for SliceRef {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let SliceRef {
            ampersand,
            lifetime,
            mutable: _,
            bracket,
            inner,
            mutability,
        } = self;
        ampersand.to_tokens(tokens);
        lifetime.to_tokens(tokens);
        mutability.to_tokens(tokens);
        bracket.surround(tokens, |tokens| {
            inner.to_tokens(tokens);
        });
    }
}

impl ToTokens for Array {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Array {
            bracket,
            inner,
            semi_token,
            len: _,
            len_token,
        } = self;
        bracket.surround(tokens, |tokens| {
            inner.to_tokens(tokens);
            semi_token.to_tokens(tokens);
            len_token.to_tokens(tokens);
        });
    }
}

impl ToTokens for Atom {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        Ident::new(self.as_ref(), Span::call_site()).to_tokens(tokens);
    }
}

impl ToTokens for Derive {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        Ident::new(self.what.as_ref(), self.span).to_tokens(tokens);
    }
}

impl ToTokens for ExternType {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        // Notional token range for error reporting purposes.
        self.type_token.to_tokens(tokens);
        self.name.rust.to_tokens(tokens);
        self.generics.to_tokens(tokens);
    }
}

impl ToTokens for TypeAlias {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        // Notional token range for error reporting purposes.
        self.type_token.to_tokens(tokens);
        self.name.rust.to_tokens(tokens);
        self.generics.to_tokens(tokens);
    }
}

impl ToTokens for Struct {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        // Notional token range for error reporting purposes.
        self.struct_token.to_tokens(tokens);
        self.name.rust.to_tokens(tokens);
        self.generics.to_tokens(tokens);
    }
}

impl ToTokens for Enum {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        // Notional token range for error reporting purposes.
        self.enum_token.to_tokens(tokens);
        self.name.rust.to_tokens(tokens);
        self.generics.to_tokens(tokens);
    }
}

impl ToTokens for ExternFn {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        // Notional token range for error reporting purposes.
        self.unsafety.to_tokens(tokens);
        self.fn_token.to_tokens(tokens);
        self.semi_token.to_tokens(tokens);
    }
}

impl ToTokens for Impl {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Impl {
            reuse: _,
            reserve: _,
            cfg: _,
            attrs: _,
            impl_token,
            impl_generics,
            negative: _,
            ty,
            brace_token,
            negative_token,
        } = self;
        impl_token.to_tokens(tokens);
        impl_generics.to_tokens(tokens);
        negative_token.to_tokens(tokens);
        ty.to_tokens(tokens);
        brace_token.surround(tokens, |_tokens| {});
    }
}

impl ToTokens for Lifetimes {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Lifetimes {
            lt_token,
            lifetimes,
            gt_token,
        } = self;
        lt_token.to_tokens(tokens);
        lifetimes.to_tokens(tokens);
        gt_token.to_tokens(tokens);
    }
}

impl ToTokens for Signature {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Signature {
            asyncness: _,
            unsafety: _,
            fn_token,
            generics: _,
            kind: _,
            args,
            ret,
            throws: _,
            native_return: _,
            native_args: _,
            paren_token,
            throws_tokens,
        } = self;
        fn_token.to_tokens(tokens);
        paren_token.surround(tokens, |tokens| {
            args.to_tokens(tokens);
        });
        if let Some(ret) = ret {
            Token![->](paren_token.span.join()).to_tokens(tokens);
            if let Some((result, langle, rangle)) = throws_tokens {
                result.to_tokens(tokens);
                langle.to_tokens(tokens);
                ret.to_tokens(tokens);
                rangle.to_tokens(tokens);
            } else {
                ret.to_tokens(tokens);
            }
        } else if let Some((result, langle, rangle)) = throws_tokens {
            Token![->](paren_token.span.join()).to_tokens(tokens);
            result.to_tokens(tokens);
            langle.to_tokens(tokens);
            token::Paren(langle.span).surround(tokens, |_| ());
            rangle.to_tokens(tokens);
        }
    }
}

impl ToTokens for EnumRepr {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let EnumRepr { atom, repr_type: _ } = self;
        atom.to_tokens(tokens);
    }
}

impl ToTokens for NamedType {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let NamedType { rust, generics } = self;
        rust.to_tokens(tokens);
        generics.to_tokens(tokens);
    }
}
