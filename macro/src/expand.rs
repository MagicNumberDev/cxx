use crate::syntax::application::Kind;
use crate::syntax::atom::Atom::*;
use crate::syntax::attrs::{self, OtherAttrs};
use crate::syntax::cfg::{CfgExpr, ComputedCfg};
use crate::syntax::file::Module;
use crate::syntax::instantiate::{ImplKey, NamedImplKey};
use crate::syntax::map::OrderedMap;
use crate::syntax::message::Message;
use crate::syntax::namespace::Namespace;
use crate::syntax::native_type::NativeType;
use crate::syntax::qualified::QualifiedName;
use crate::syntax::report::Errors;
use crate::syntax::set::UnorderedSet;
use crate::syntax::symbol::Symbol;
use crate::syntax::trivial::TrivialReason;
use crate::syntax::types::ConditionalImpl;
use crate::syntax::unpin::UnpinReason;
use crate::syntax::{
    self, Api, Doc, Enum, ExternFn, ExternType, FnKind, Lang, Pair, Signature, Struct, Trait, Type,
    TypeAlias, Types, check, mangle,
};
use crate::type_id::Crate;
use crate::{derive, generics};
use proc_macro2::{Ident, Span, TokenStream};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use std::fmt::{self, Display, Write as _};
use std::mem;
use syn::{GenericParam, Generics, Lifetime, Result, Token, Visibility, parse_quote};

pub(crate) fn bridge(mut ffi: Module) -> Result<TokenStream> {
    let ref mut errors = Errors::new();

    // Module-level #[cxx_alias(Name = Type)] is a Rust-only projection.
    // Keep selectors out of the API list seen by both operation collectors.
    let (aliases, attributes): (Vec<_>, Vec<_>) = mem::take(&mut ffi.attrs)
        .into_iter()
        .partition(|attr| attr.path().is_ident("cxx_alias"));
    let mut cfg = CfgExpr::Unconditional;
    let mut doc = Doc::new();
    let attrs = attrs::parse(
        errors,
        attributes,
        attrs::Parser {
            cfg: Some(&mut cfg),
            doc: Some(&mut doc),
            ..Default::default()
        },
    );

    let content = mem::take(&mut ffi.content);
    let trusted = ffi.unsafety.is_some();
    let namespace = &ffi.namespace;
    let ref mut apis = syntax::parse_items(errors, content, trusted, namespace);
    // Gate both the shim and any impls collected from its signature on the
    // bridge target, which may differ from the proc macro host.
    for api in apis.iter_mut() {
        if let Api::CxxFunction(efn) | Api::RustFunction(efn) = api
            && needs_pointer_atomics(efn)
        {
            let attr = parse_quote!(#[cfg(target_has_atomic = "ptr")]);
            efn.cfg.merge_and(syntax::cfg::parse_attribute(&attr)?);
            efn.attrs.cfg.push(attr);
        }
    }
    let ref types = Types::collect(errors, apis);
    errors.propagate()?;

    let generator = check::Generator::Macro;
    check::typecheck(errors, apis, types, generator);
    errors.propagate()?;

    let aliases = expand_aliases(aliases, types)?;
    expand(ffi, doc, attrs, apis, types, aliases)
}

// Parse each selector in isolation using the bridge's existing type grammar.
// Only the type and cfg from the checked bridge may reach the output. In
// particular, naming a nested pointer must not turn a projection into an owner.
fn expand_aliases(aliases: Vec<syn::Attribute>, types: &Types) -> Result<TokenStream> {
    use crate::syntax::PointerMode;
    use crate::syntax::file::Item;
    use syn::parse::ParseStream;

    let mut names = UnorderedSet::new();
    let mut out = TokenStream::new();
    for attr in aliases {
        let (name, ty) = attr.parse_args_with(|input: ParseStream| {
            let name: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            let ty: syn::Type = input.parse()?;
            Ok((name, ty))
        })?;
        if name
            .to_string()
            .trim_start_matches("r#")
            .starts_with("cxxbridge")
            || syntax::Atom::from(&name).is_some()
            || syntax::application::Constructor::from_name(&name).is_some()
            || types.resolutions.contains_key(&name)
            || types.templates.contains_key(&name)
            || !names.insert(name.clone())
        {
            return Err(syn::Error::new(
                name.span(),
                "duplicate or reserved bridge alias name",
            ));
        }
        let mut errors = Errors::new();
        let mut selector = syntax::parse_items(
            &mut errors,
            vec![Item::Impl(syn::parse2(quote!(impl #ty {}))?)],
            false,
            &Namespace::ROOT,
        );
        errors.propagate()?;
        let Some(Api::Impl(mut selector)) = selector.pop() else {
            unreachable!()
        };
        if !selector.ty.is_native_container() && !matches!(selector.ty, Type::Apply(_)) {
            return Err(syn::Error::new_spanned(ty, "expected a bridge composition"));
        }
        // An isolated selector does not know about named template instances
        // or whether a handle occurs only as a projection. Match only modes
        // that actually exist, preferring a by-value use when there is one.
        for mode in [PointerMode::Tagged, PointerMode::Borrowed] {
            if types.all.contains_key(&selector.ty) {
                break;
            }
            if let Type::UniquePtr(ptr) | Type::SharedPtr(ptr) | Type::WeakPtr(ptr) =
                &mut selector.ty
            {
                ptr.pointer = mode;
            }
        }
        let Some((&actual, cfg)) = (&types.all).into_iter().find(|(t, _)| **t == &selector.ty)
        else {
            return Err(syn::Error::new_spanned(
                ty,
                "alias target is not used in this bridge; an alias cannot request new operations",
            ));
        };
        // Nested native arguments and value carriers have already passed
        // closed_target. Flat smart pointers can still carry a lifetime.
        if types.contains_elided_lifetime(actual)
            || matches!(actual.leaf(), Type::Ident(id) if !id.generics.lifetimes.is_empty())
        {
            return Err(syn::Error::new_spanned(
                ty,
                "bridge aliases require a type without borrowed lifetimes",
            ));
        }
        // Spell an unambiguous owner directly. A shared reference with a
        // separately gated factory must use the cfg-selected handle instead.
        let mut target = TokenStream::new();
        if let Some(node) = actual.native_constructor()
            && node.pointer == PointerMode::Tagged
            && let Some(key) = actual.impl_key(&types.type_names())
            && types
                .impls
                .primary
                .get(&key)
                .is_some_and(|op| op.cfg == *cfg)
        {
            node.write_rust_type(&mut target, &node.inner, node.inner.leaf());
        } else {
            actual.to_tokens(&mut target);
        }
        let cfg = cfg.into_attr();
        out.extend(quote! { #cfg pub type #name = #target; });
    }
    Ok(out)
}

fn needs_pointer_atomics(sig: &Signature) -> bool {
    fn contains_arc(ty: &Type) -> bool {
        match ty {
            Type::Apply(a) => {
                matches!(a.kind, Kind::Arc | Kind::Weak) || a.args.iter().any(contains_arc)
            }
            Type::Fn(callback) => needs_pointer_atomics(callback),
            _ => false,
        }
    }

    sig.args.iter().any(|arg| contains_arc(&arg.ty)) || sig.ret.as_ref().is_some_and(contains_arc)
}

struct MarkerRegistry {
    seen: Vec<(Ident, &'static str, String)>,
}

impl MarkerRegistry {
    fn new() -> Self {
        MarkerRegistry { seen: Vec::new() }
    }

    fn claim(
        &mut self,
        marker: &Ident,
        operation: &'static str,
        identity: &NativeType,
        span: Span,
    ) -> Result<bool> {
        let name = marker.to_string();
        let identity = identity.to_fully_qualified();
        if let Some((_, previous_operation, previous_identity)) =
            self.seen.iter().find(|(seen, _, _)| seen == &name)
        {
            if previous_operation == &operation && previous_identity == &identity {
                return Ok(false);
            }
            return Err(syn::Error::new(
                span,
                format!(
                    "operation marker collision: `{name}` would be generated for both {previous_operation} `{previous_identity}` and {operation} `{identity}`"
                ),
            ));
        }
        self.seen.push((marker.clone(), operation, identity));
        Ok(true)
    }
}

fn marker_identity(ty: &Type, types: &Types) -> NativeType {
    NativeType::resolve(ty, &types.type_names())
        .expect("native operation type must have a resolved identity")
}

fn encode_marker_identity(out: &mut String, identity: &NativeType) {
    match identity.reference {
        None => out.push('r'),
        Some(lvalue) if lvalue.mutable => out.push('m'),
        Some(_) => out.push('s'),
    }
    out.push('_');
    write!(out, "{}_", identity.name.len()).unwrap();
    for segment in &identity.name {
        write!(out, "{}_", segment.len()).unwrap();
        for byte in segment.bytes() {
            write!(out, "{byte:02x}").unwrap();
        }
        out.push('_');
    }
    match identity.extent {
        None => out.push('n'),
        Some(extent) => write!(out, "e{extent}_").unwrap(),
    }
    write!(out, "{}_", identity.args.len()).unwrap();
    for argument in &identity.args {
        encode_marker_identity(out, argument);
    }
}

fn operation_marker_ident(prefix: &str, identity: &NativeType) -> Ident {
    let mut name = String::from("cxxbridgeOps");
    name.push_str(prefix);
    encode_marker_identity(&mut name, identity);
    Ident::new(&name, Span::call_site())
}

fn native_read_marker(key: &NamedImplKey, types: &Types) -> Ident {
    operation_marker_ident("NativeRead_", &marker_identity(key.outer, types))
}

fn native_lookup_marker(key: &NamedImplKey, types: &Types) -> Ident {
    operation_marker_ident("NativeLookup_", &marker_identity(key.outer, types))
}

fn rust_read_marker(key: &NamedImplKey, types: &Types) -> Ident {
    operation_marker_ident("RustRead_", &marker_identity(key.outer, types))
}

fn expand(
    ffi: Module,
    doc: Doc,
    attrs: OtherAttrs,
    apis: &[Api],
    types: &Types,
    mut expanded: TokenStream,
) -> Result<TokenStream> {
    let mut hidden = TokenStream::new();
    let mut forbid = TokenStream::new();

    for api in apis {
        if let Api::RustType(ety) = api {
            expanded.extend(expand_rust_type_import(ety));
            hidden.extend(expand_rust_type_assert_unpin(ety, types));
        }
    }

    for api in apis {
        match api {
            Api::Include(_) | Api::Impl(_) => {}
            Api::Struct(strct) => {
                expanded.extend(expand_struct(strct));
                expanded.extend(expand_associated_functions(&strct.name.rust, types));
                hidden.extend(expand_struct_nonempty(strct));
                hidden.extend(expand_struct_operators(strct));
                forbid.extend(expand_struct_forbid_drop(strct));
            }
            Api::Enum(enm) => expanded.extend(expand_enum(enm)),
            Api::CxxType(ety) if ety.template.is_some() => {
                // A template is not a type; only its instances are.
            }
            Api::CxxType(ety) => {
                let ident = &ety.name.rust;
                if types.structs.contains_key(ident) {
                    hidden.extend(expand_extern_shared_struct(ety, &ffi));
                } else if !types.enums.contains_key(ident) {
                    expanded.extend(expand_cxx_type(ety, types));
                    expanded.extend(expand_associated_functions(&ety.name.rust, types));
                    hidden.extend(expand_cxx_type_assert_pinned(ety, types));
                }
            }
            Api::CxxFunction(efn) => {
                if efn.self_type().is_none() || efn.receiver().is_some_and(|r| r.native.is_some()) {
                    expanded.extend(expand_cxx_function_shim(efn, types));
                }
            }
            Api::RustType(ety) => {
                expanded.extend(expand_rust_type_impl(ety));
                expanded.extend(expand_associated_functions(&ety.name.rust, types));
                hidden.extend(expand_rust_type_layout(ety, types));
            }
            Api::RustFunction(efn) => hidden.extend(expand_rust_function_shim(efn, types)),
            Api::TypeAlias(alias) => {
                expanded.extend(expand_type_alias(alias));
                expanded.extend(expand_associated_functions(&alias.name.rust, types));
                hidden.extend(expand_type_alias_verify(alias, types));
            }
        }
    }

    if types
        .into_iter()
        .any(|ty| ty.native_application() || ty.rust_container())
    {
        expanded.extend(quote! { #[doc(hidden)] pub enum cxxbridgeNativeOps {} });
    }
    expanded.extend(expand_pointer_tags(types));
    // A map or set reached through another type requests reads only. An
    // explicit impl additionally requires lookup in the selected provider.
    if types
        .into_iter()
        .any(|ty| matches!(ty, Type::Apply(a) if a.kind.lookup()))
    {
        expanded.extend(quote! {
            #[doc(hidden)]
            #[diagnostic::on_unimplemented(
                message = "missing lookup operation for `{Self}` in the selected bridge",
                note = "add an explicit impl for this collection in the #[cxx_reuse] provider"
            )]
            pub trait cxxbridgeLookup {}
        });
    }
    let mut markers = MarkerRegistry::new();
    for (ty, cfg) in &types.all {
        if let Some(target) = types.arc_target_alias(ty) {
            let cfg = cfg.into_attr();
            hidden.extend(quote! {
                #cfg
                const _: fn() = {
                    fn require_rust_type<T: ::cxx::private::RustType>() {}
                    require_rust_type::<#target>
                };
            });
        }
        // A borrowed smart pointer uses a tag even if its only use is an
        // opaque native credential and no read operation is instantiated.
        if let Some(node) = ty.native_constructor()
            && node.pointer == syntax::PointerMode::Borrowed
            && node.inner.leaf().is_atom()
        {
            let marker = node.standard_marker();
            let cfg = cfg.into_attr();
            let identity = marker_identity(ty, types);
            if !markers.claim(&marker, "pointer-read", &identity, node.name.span())? {
                continue;
            }
            if let Some(source) = types.imports.get(ty) {
                expanded.extend(quote! { #cfg #[doc(hidden)] #[allow(unused_imports)] pub use #source::#marker; });
            } else {
                expanded.extend(quote! { #cfg #[doc(hidden)] pub enum #marker {} });
            }
        }
    }

    for (impl_key, conditional_impl) in &types.impls.primary {
        let key = impl_key.key();
        if matches!(impl_key, ImplKey::Lookup(_)) {
            let ty = key.outer;
            let cfg = conditional_impl.cfg.into_attr();
            expanded.extend(quote! { #cfg impl cxxbridgeLookup for #ty {} });
        }
        if let Some(provider) = types.imports.get(key.outer)
            && key.outer.native_constructor().is_some()
        {
            expanded.extend(expand_import_check(impl_key, conditional_impl, provider));
            continue;
        }
        match impl_key {
            ImplKey::NativeRead(k) | ImplKey::Lookup(k) if k.outer.native_application() => {
                let lookup = matches!(impl_key, ImplKey::Lookup(_));
                let marker = if lookup {
                    native_lookup_marker(k, types)
                } else {
                    native_read_marker(k, types)
                };
                let operation = if lookup {
                    "native-lookup"
                } else {
                    "native-read"
                };
                let identity = marker_identity(k.outer, types);
                let fresh = markers.claim(&marker, operation, &identity, k.begin_span)?;
                if fresh && types.imports.get(k.outer).is_none() {
                    let cfg = conditional_impl.cfg.into_attr();
                    expanded.extend(quote! { #cfg #[doc(hidden)] pub enum #marker {} });
                }
            }
            ImplKey::NativeRead(k) if k.outer.rust_container() => {
                let marker = rust_read_marker(k, types);
                let identity = marker_identity(k.outer, types);
                let fresh = markers.claim(&marker, "rust-read", &identity, k.begin_span)?;
                if fresh && types.imports.get(k.outer).is_none() {
                    let cfg = conditional_impl.cfg.into_attr();
                    expanded.extend(quote! { #cfg #[doc(hidden)] pub enum #marker {} });
                }
            }
            _ => {}
        }
        if !matches!(
            impl_key,
            ImplKey::VectorReserve(_) | ImplKey::PointerRead(_)
        ) && key
            .outer
            .native_constructor()
            .is_some_and(crate::syntax::Ty1::needs_marker)
            && key.inner.leaf().is_atom()
        {
            let marker = key.outer.native_constructor().unwrap().standard_marker();
            let cfg = conditional_impl.cfg.into_attr();
            let operation = match impl_key {
                ImplKey::UniquePtr(_) => "unique-ptr-owner",
                ImplKey::SharedPtr(_) => "shared-ptr-owner",
                ImplKey::WeakPtr(_) => "weak-ptr-owner",
                ImplKey::VectorRead(_) => "vector-read",
                ImplKey::CxxOptional(_) => "optional-read",
                _ => "native-operation",
            };
            let identity = marker_identity(key.outer, types);
            if markers.claim(&marker, operation, &identity, key.begin_span)? {
                expanded.extend(quote! { #cfg #[doc(hidden)] pub enum #marker {} });
            }
        }
        match impl_key {
            ImplKey::NativeRead(key) | ImplKey::Lookup(key) if key.outer.rust_container() => {
                expanded.extend(expand_rust_container(
                    key,
                    conditional_impl,
                    types,
                    matches!(impl_key, ImplKey::Lookup(_)),
                ));
            }
            ImplKey::NativeRead(key) => {
                expanded.extend(expand_native_read(key, conditional_impl, types));
            }
            ImplKey::Lookup(key) => expanded.extend(expand_lookup(key, conditional_impl, types)),
            ImplKey::RustBox(ident) => {
                hidden.extend(expand_rust_box(ident, types, conditional_impl));
            }
            ImplKey::RustVec(ident) => {
                hidden.extend(expand_rust_vec(ident, types, conditional_impl));
            }
            ImplKey::UniquePtr(ident) => {
                expanded.extend(expand_unique_ptr(ident, types, conditional_impl));
            }
            ImplKey::SharedPtr(ident) => {
                expanded.extend(expand_shared_ptr(ident, types, conditional_impl));
            }
            ImplKey::WeakPtr(ident) => {
                expanded.extend(expand_weak_ptr(ident, types, conditional_impl));
            }
            ImplKey::PointerRead(key) => {
                let tag = operation_marker(key, conditional_impl, types);
                expanded.extend(expand_pointer_read(key, conditional_impl, types, tag));
            }
            ImplKey::VectorReserve(key) => {
                expanded.extend(expand_vector_reserve(key, conditional_impl, types));
            }
            ImplKey::VectorRead(key) => {
                expanded.extend(expand_vector_read(key, conditional_impl, types));
            }
            ImplKey::CxxVector(ident) => {
                expanded.extend(expand_cxx_vector(ident, conditional_impl, types));
            }
            ImplKey::CxxOptional(ident) => {
                expanded.extend(expand_cxx_optional(ident, conditional_impl, types));
            }
        }
    }

    if !forbid.is_empty() {
        hidden.extend(expand_forbid(forbid));
    }

    // Work around https://github.com/rust-lang/rust/issues/67851.
    if !hidden.is_empty() {
        expanded.extend(quote! {
            #[doc(hidden)]
            const _: () = {
                #hidden
            };
        });
    }

    let all_attrs = attrs.all();
    let vis = &ffi.vis;
    let mod_token = &ffi.mod_token;
    let ident = &ffi.ident;
    let span = ffi.brace_token.span;
    let expanded = quote_spanned!(span=> {#expanded});

    Ok(quote! {
        #doc
        #all_attrs
        #[deny(improper_ctypes, improper_ctypes_definitions)]
        #[allow(clippy::unknown_lints)]
        #[allow(
            non_camel_case_types,
            non_snake_case,
            clippy::extra_unused_type_parameters,
            clippy::items_after_statements,
            clippy::no_effect_underscore_binding,
            clippy::unsafe_derive_deserialize,
            clippy::upper_case_acronyms,
            clippy::use_self,
        )]
        #vis #mod_token #ident #expanded
    })
}

// This trait names a concrete handle, it grants no pointer operations. Only
// the tag is imported. The pointer kind and target are fixed by this bridge.
fn expand_pointer_tags(types: &Types) -> TokenStream {
    use crate::syntax::PointerMode;
    let mut tags = TokenStream::new();
    for (ty, cfg) in &types.all {
        let Some(node) = ty.native_constructor() else {
            continue;
        };
        let borrowed = node.pointer == PointerMode::Borrowed;
        if node.pointer == PointerMode::Default
            || (borrowed && !node.inner.leaf().native_application())
        {
            continue;
        }
        let inner = &node.inner;
        let kind = node.pointer_kind();
        let name = &node.name;
        let leaf = inner.leaf();
        let tag = if leaf.native_application() {
            match types.imports.get(ty) {
                Some(provider) => quote_spanned! {provider.segments[0].ident.span()=>
                    <#inner as #provider::cxxbridgePointerTag<::cxx::memory::#kind, #borrowed>>::Tag
                },
                None => quote!(cxxbridgeNativeOps),
            }
        } else if leaf.is_atom() {
            node.standard_marker().into_token_stream()
        } else {
            quote!(#leaf)
        };
        let key = ty.impl_key(&types.type_names()).unwrap();
        let active = types.impls.primary.get(&key).map_or(cfg, |op| &op.cfg);
        let enabled = active.into_attr();
        let handle = if borrowed {
            quote!(::cxx::memory::PtrRef<#inner, ::cxx::memory::#kind, Self::Tag>)
        } else {
            quote!(::cxx::#name<#inner, Self::Tag>)
        };
        tags.extend(quote! {
            #enabled impl cxxbridgePointerTag<::cxx::memory::#kind, #borrowed> for #inner {
                type Tag = #tag;
                type Handle = #handle;
            }
        });
        if borrowed || enabled.is_none() || active == cfg {
            continue;
        }
        // A conditional factory can disappear while a shared borrow survives.
        // The same signature then refers to a view with no owner operations.
        let owner = active.as_meta();
        let uses = cfg.into_attr();
        let identity = marker_identity(ty, types);
        let existing = types.impls.primary.keys().find(
            |k| matches!(k, ImplKey::PointerRead(p) if p.symbol == mangle::instance(&identity)),
        );
        let view = if let Some(read) = existing {
            let outer = read.key().outer;
            quote!(#outer)
        } else {
            let marker = operation_marker_ident("PointerRead_", &identity);
            let marker_def = quote! { #[doc(hidden)] pub enum #marker {} };
            if let Some((read, condition)) = types.impls.projections.get(&identity) {
                let op = ConditionalImpl::from(condition.clone());
                let body = expand_pointer_read(read.key(), &op, types, quote!(#marker));
                tags.extend(
                    quote! { #uses #[cfg(not(#owner))] #marker_def #[cfg(not(#owner))] #body },
                );
            } else {
                tags.extend(quote! { #uses #[cfg(not(#owner))] #marker_def });
            }
            quote!(::cxx::memory::PtrRef<#inner, ::cxx::memory::#kind, #marker>)
        };
        tags.extend(quote! {
            #uses #[cfg(not(#owner))]
            impl cxxbridgePointerTag<::cxx::memory::#kind, false> for #inner {
                type Tag = ();
                type Handle = #view;
            }
        });
    }
    if tags.is_empty() && !types.into_iter().any(Type::native_application) {
        return tags;
    }
    quote! {
        #[doc(hidden)]
        #[diagnostic::on_unimplemented(
            message = "missing pointer operation for `{Self}` and `{Kind}` in the selected bridge (borrowed = {BORROWED})",
            note = "provide the requested pointer kind and access mode in the #[cxx_reuse] provider"
        )]
        pub trait cxxbridgePointerTag<Kind, const BORROWED: bool> { type Tag; type Handle; }
        #tags
    }
}

fn expand_struct(strct: &Struct) -> TokenStream {
    let ident = &strct.name.rust;
    let doc = &strct.doc;
    let all_attrs = strct.attrs.all();
    let cfg_and_lint_attrs = strct.attrs.cfg_and_lint();
    let generics = &strct.generics;
    let type_id = type_id(&strct.name);
    let fields = strct.fields.iter().map(|field| {
        let doc = &field.doc;
        let all_attrs = field.attrs.all();
        // This span on the pub makes "private type in public interface" errors
        // appear in the right place.
        let vis = field.visibility;
        quote!(#doc #all_attrs #vis #field)
    });
    let mut derives = None;
    let derived_traits = derive::expand_struct(strct, &mut derives);

    let span = ident.span();
    let visibility = strct.visibility;
    let struct_token = strct.struct_token;
    let struct_def = quote_spanned! {span=>
        #visibility #struct_token #ident #generics {
            #(#fields,)*
        }
    };

    let align = strct.align.as_ref().map(|align| quote!(, align(#align)));

    quote! {
        #doc
        #derives
        #all_attrs
        #[repr(C #align)]
        #struct_def

        #cfg_and_lint_attrs
        #[automatically_derived]
        unsafe impl #generics ::cxx::ExternType for #ident #generics {
            #[allow(unused_attributes)] // incorrect lint
            #[doc(hidden)]
            type Id = #type_id;
            type Kind = ::cxx::kind::Trivial;
        }

        #derived_traits
    }
}

fn expand_struct_nonempty(strct: &Struct) -> TokenStream {
    let has_unconditional_field = strct
        .fields
        .iter()
        .any(|field| matches!(field.cfg, CfgExpr::Unconditional));
    if has_unconditional_field {
        return TokenStream::new();
    }

    let mut fields = strct.fields.iter();
    let mut cfg = ComputedCfg::from(&fields.next().unwrap().cfg);
    fields.for_each(|field| cfg.merge_or(&field.cfg));

    if let ComputedCfg::Leaf(CfgExpr::Unconditional) = cfg {
        // At least one field is unconditional, nothing to check.
        TokenStream::new()
    } else {
        let meta = cfg.as_meta();
        let msg = "structs without any fields are not supported";
        let error = syn::Error::new_spanned(strct, msg).into_compile_error();
        quote! {
            #[cfg(not(#meta))]
            #error
        }
    }
}

fn expand_struct_operators(strct: &Struct) -> TokenStream {
    let ident = &strct.name.rust;
    let generics = &strct.generics;
    let cfg_and_lint_attrs = strct.attrs.cfg_and_lint();
    let mut operators = TokenStream::new();

    for derive in &strct.derives {
        let span = derive.span;
        match derive.what {
            Trait::PartialEq => {
                let link_name = mangle::operator(&strct.name, "eq");
                let local_name = format_ident!("__operator_eq_{}", strct.name.rust);
                let prevent_unwind_label = format!("::{} as PartialEq>::eq", strct.name.rust);
                operators.extend(quote_spanned! {span=>
                    #cfg_and_lint_attrs
                    #[doc(hidden)]
                    #[unsafe(export_name = #link_name)]
                    extern "C" fn #local_name #generics(lhs: &#ident #generics, rhs: &#ident #generics) -> ::cxx::core::primitive::bool {
                        let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                        ::cxx::private::prevent_unwind(__fn, || *lhs == *rhs)
                    }
                });

                if !derive::contains(&strct.derives, Trait::Eq) {
                    let link_name = mangle::operator(&strct.name, "ne");
                    let local_name = format_ident!("__operator_ne_{}", strct.name.rust);
                    let prevent_unwind_label = format!("::{} as PartialEq>::ne", strct.name.rust);
                    operators.extend(quote_spanned! {span=>
                        #cfg_and_lint_attrs
                        #[doc(hidden)]
                        #[unsafe(export_name = #link_name)]
                        extern "C" fn #local_name #generics(lhs: &#ident #generics, rhs: &#ident #generics) -> ::cxx::core::primitive::bool {
                            let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                            ::cxx::private::prevent_unwind(__fn, || *lhs != *rhs)
                        }
                    });
                }
            }
            Trait::PartialOrd => {
                let link_name = mangle::operator(&strct.name, "lt");
                let local_name = format_ident!("__operator_lt_{}", strct.name.rust);
                let prevent_unwind_label = format!("::{} as PartialOrd>::lt", strct.name.rust);
                operators.extend(quote_spanned! {span=>
                    #cfg_and_lint_attrs
                    #[doc(hidden)]
                    #[unsafe(export_name = #link_name)]
                    extern "C" fn #local_name #generics(lhs: &#ident #generics, rhs: &#ident #generics) -> ::cxx::core::primitive::bool {
                        let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                        ::cxx::private::prevent_unwind(__fn, || *lhs < *rhs)
                    }
                });

                let link_name = mangle::operator(&strct.name, "le");
                let local_name = format_ident!("__operator_le_{}", strct.name.rust);
                let prevent_unwind_label = format!("::{} as PartialOrd>::le", strct.name.rust);
                operators.extend(quote_spanned! {span=>
                    #cfg_and_lint_attrs
                    #[doc(hidden)]
                    #[unsafe(export_name = #link_name)]
                    extern "C" fn #local_name #generics(lhs: &#ident #generics, rhs: &#ident #generics) -> ::cxx::core::primitive::bool {
                        let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                        ::cxx::private::prevent_unwind(__fn, || *lhs <= *rhs)
                    }
                });

                if !derive::contains(&strct.derives, Trait::Ord) {
                    let link_name = mangle::operator(&strct.name, "gt");
                    let local_name = format_ident!("__operator_gt_{}", strct.name.rust);
                    let prevent_unwind_label = format!("::{} as PartialOrd>::gt", strct.name.rust);
                    operators.extend(quote_spanned! {span=>
                        #cfg_and_lint_attrs
                        #[doc(hidden)]
                        #[unsafe(export_name = #link_name)]
                        extern "C" fn #local_name #generics(lhs: &#ident #generics, rhs: &#ident #generics) -> ::cxx::core::primitive::bool {
                            let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                            ::cxx::private::prevent_unwind(__fn, || *lhs > *rhs)
                        }
                    });

                    let link_name = mangle::operator(&strct.name, "ge");
                    let local_name = format_ident!("__operator_ge_{}", strct.name.rust);
                    let prevent_unwind_label = format!("::{} as PartialOrd>::ge", strct.name.rust);
                    operators.extend(quote_spanned! {span=>
                        #cfg_and_lint_attrs
                        #[doc(hidden)]
                        #[unsafe(export_name = #link_name)]
                        extern "C" fn #local_name #generics(lhs: &#ident #generics, rhs: &#ident #generics) -> ::cxx::core::primitive::bool {
                            let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                            ::cxx::private::prevent_unwind(__fn, || *lhs >= *rhs)
                        }
                    });
                }
            }
            Trait::Hash => {
                let link_name = mangle::operator(&strct.name, "hash");
                let local_name = format_ident!("__operator_hash_{}", strct.name.rust);
                let prevent_unwind_label = format!("::{} as Hash>::hash", strct.name.rust);
                operators.extend(quote_spanned! {span=>
                    #cfg_and_lint_attrs
                    #[doc(hidden)]
                    #[unsafe(export_name = #link_name)]
                    #[allow(clippy::cast_possible_truncation)]
                    extern "C" fn #local_name #generics(this: &#ident #generics) -> ::cxx::core::primitive::usize {
                        let __fn = ::cxx::core::concat!("<", ::cxx::core::module_path!(), #prevent_unwind_label);
                        ::cxx::private::prevent_unwind(__fn, || ::cxx::private::hash(this))
                    }
                });
            }
            _ => {}
        }
    }

    operators
}

fn expand_struct_forbid_drop(strct: &Struct) -> TokenStream {
    let ident = &strct.name.rust;
    let generics = &strct.generics;
    let cfg_and_lint_attrs = strct.attrs.cfg_and_lint();
    let span = ident.span();
    let impl_token = Token![impl](strct.visibility.span);

    quote_spanned! {span=>
        #cfg_and_lint_attrs
        #[automatically_derived]
        #impl_token #generics self::Drop for super::#ident #generics {}
    }
}

fn expand_enum(enm: &Enum) -> TokenStream {
    let ident = &enm.name.rust;
    let doc = &enm.doc;
    let all_attrs = enm.attrs.all();
    let cfg_and_lint_attrs = enm.attrs.cfg_and_lint();
    let repr = &enm.repr;
    let type_id = type_id(&enm.name);
    let variants = enm.variants.iter().map(|variant| {
        let doc = &variant.doc;
        let all_attrs = variant.attrs.all();
        let variant_ident = &variant.name.rust;
        let discriminant = &variant.discriminant;
        let span = variant_ident.span();
        Some(quote_spanned! {span=>
            #doc
            #all_attrs
            #[allow(dead_code)]
            pub const #variant_ident: Self = #ident { repr: #discriminant };
        })
    });
    let mut derives = None;
    let derived_traits = derive::expand_enum(enm, &mut derives);

    let span = ident.span();
    let visibility = enm.visibility;
    let struct_token = Token![struct](enm.enum_token.span);
    let enum_repr = quote! {
        #[allow(missing_docs)]
        pub repr: #repr,
    };
    let enum_def = quote_spanned! {span=>
        #visibility #struct_token #ident {
            #enum_repr
        }
    };

    quote! {
        #doc
        #derives
        #all_attrs
        #[repr(transparent)]
        #enum_def

        #cfg_and_lint_attrs
        #[allow(non_upper_case_globals)]
        impl #ident {
            #(#variants)*
        }

        #cfg_and_lint_attrs
        #[automatically_derived]
        unsafe impl ::cxx::ExternType for #ident {
            #[allow(unused_attributes)] // incorrect lint
            #[doc(hidden)]
            type Id = #type_id;
            type Kind = ::cxx::kind::Trivial;
        }

        #derived_traits
    }
}

fn expand_cxx_type(ety: &ExternType, types: &Types) -> TokenStream {
    let ident = &ety.name.rust;
    let doc = &ety.doc;
    let all_attrs = ety.attrs.all();
    let cfg_and_lint_attrs = ety.attrs.cfg_and_lint();
    let generics = &ety.generics;
    let type_id = extern_type_id(types, &ety.name);

    let lifetime_fields = ety.generics.lifetimes.iter().map(|lifetime| {
        let field = format_ident!("_lifetime_{}", lifetime.ident);
        quote!(#field: ::cxx::core::marker::PhantomData<&#lifetime ()>)
    });
    let repr_fields = quote! {
        _private: ::cxx::private::Opaque,
        #(#lifetime_fields,)*
    };

    let span = ident.span();
    let visibility = &ety.visibility;
    let struct_token = Token![struct](ety.type_token.span);
    let extern_type_def = quote_spanned! {span=>
        #visibility #struct_token #ident #generics {
            #repr_fields
        }
    };

    quote! {
        #doc
        #all_attrs
        #[repr(C)]
        #extern_type_def

        #cfg_and_lint_attrs
        #[automatically_derived]
        unsafe impl #generics ::cxx::ExternType for #ident #generics {
            #[allow(unused_attributes)] // incorrect lint
            #[doc(hidden)]
            type Id = #type_id;
            type Kind = ::cxx::kind::Opaque;
        }
    }
}

fn expand_cxx_type_assert_pinned(ety: &ExternType, types: &Types) -> TokenStream {
    let ident = &ety.name.rust;
    let cfg_and_lint_attrs = ety.attrs.cfg_and_lint();
    let infer = Token![_](ident.span());

    let resolve = types.resolve(ident);
    let lifetimes = resolve.generics.to_underscore_lifetimes();

    quote! {
        #cfg_and_lint_attrs
        let _: fn() = {
            // Derived from https://github.com/nvzqz/static-assertions-rs.
            trait __AmbiguousIfImpl<A> {
                fn infer() {}
            }

            #[automatically_derived]
            impl<T> __AmbiguousIfImpl<()> for T
            where
                T: ?::cxx::core::marker::Sized
            {}

            #[allow(dead_code)]
            struct __Invalid;

            #[automatically_derived]
            impl<T> __AmbiguousIfImpl<__Invalid> for T
            where
                T: ?::cxx::core::marker::Sized + ::cxx::core::marker::Unpin,
            {}

            // If there is only one specialized trait impl, type inference with
            // `_` can be resolved and this can compile. Fails to compile if
            // user has added a manual Unpin impl for their opaque C++ type as
            // then `__AmbiguousIfImpl<__Invalid>` also exists.
            <#ident #lifetimes as __AmbiguousIfImpl<#infer>>::infer
        };
    }
}

fn expand_extern_shared_struct(ety: &ExternType, ffi: &Module) -> TokenStream {
    let module = &ffi.ident;
    let name = &ety.name.rust;
    let namespaced_name = display_namespaced(&ety.name);
    let cfg_and_lint_attrs = ety.attrs.cfg_and_lint();

    let visibility = match &ffi.vis {
        Visibility::Public(_) => "pub ".to_owned(),
        Visibility::Restricted(vis) => {
            format!(
                "pub(in {}) ",
                vis.path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
            )
        }
        Visibility::Inherited => String::new(),
    };

    let namespace_attr = if ety.name.namespace == Namespace::ROOT {
        String::new()
    } else {
        format!(
            "#[namespace = \"{}\"]\n        ",
            ety.name
                .namespace
                .iter()
                .map(Ident::to_string)
                .collect::<Vec<_>>()
                .join("::"),
        )
    };

    let message = format!(
        "\
        \nShared struct redeclared as an unsafe extern C++ type is deprecated.\
        \nIf this is intended to be a shared struct, remove this `type {name}`.\
        \nIf this is intended to be an extern type, change it to:\
        \n\
        \n    use cxx::ExternType;\
        \n    \
        \n    #[repr(C)]\
        \n    {visibility}struct {name} {{\
        \n        ...\
        \n    }}\
        \n    \
        \n    unsafe impl ExternType for {name} {{\
        \n        type Id = cxx::type_id!(\"{namespaced_name}\");\
        \n        type Kind = cxx::kind::Trivial;\
        \n    }}\
        \n    \
        \n    {visibility}mod {module} {{\
        \n        {namespace_attr}extern \"C++\" {{\
        \n            type {name} = crate::{name};\
        \n        }}\
        \n        ...\
        \n    }}",
    );

    quote! {
        #cfg_and_lint_attrs
        #[deprecated = #message]
        struct #name {}

        #cfg_and_lint_attrs
        let _ = #name {};
    }
}

fn expand_associated_functions(self_type: &Ident, types: &Types) -> TokenStream {
    let Some(functions) = types.associated_fn.get(self_type) else {
        return TokenStream::new();
    };

    let resolve = types.resolve(self_type);
    let self_type_cfg_attrs = resolve.attrs.cfg();
    let elided_lifetime = Lifetime::new("'_", Span::call_site());
    let mut group_by_lifetimes = OrderedMap::new();
    let mut tokens = TokenStream::new();

    for efn in functions {
        match efn.lang {
            Lang::Cxx | Lang::CxxUnwind => {}
            Lang::Rust => continue,
        }
        let mut impl_lifetimes = Vec::new();
        let mut self_type_lifetimes = Vec::new();
        let self_lt_token;
        let self_gt_token;
        match &efn.kind {
            FnKind::Method(receiver) if receiver.ty.generics.lt_token.is_some() => {
                for lifetime in &receiver.ty.generics.lifetimes {
                    if lifetime.ident != "_"
                        && efn
                            .generics
                            .lifetimes()
                            .any(|param| param.lifetime == *lifetime)
                    {
                        impl_lifetimes.push(lifetime);
                    }
                    self_type_lifetimes.push(lifetime);
                }
                self_lt_token = receiver.ty.generics.lt_token;
                self_gt_token = receiver.ty.generics.gt_token;
            }
            _ => {
                self_type_lifetimes.resize(resolve.generics.lifetimes.len(), &elided_lifetime);
                self_lt_token = resolve.generics.lt_token;
                self_gt_token = resolve.generics.gt_token;
            }
        }
        if efn.undeclared_lifetimes().is_empty()
            && self_type_lifetimes.len() == resolve.generics.lifetimes.len()
        {
            group_by_lifetimes
                .entry((impl_lifetimes, self_type_lifetimes))
                .or_insert_with(Vec::new)
                .push(efn);
        } else {
            let impl_token = Token![impl](efn.name.rust.span());
            let impl_lt_token = efn.generics.lt_token;
            let impl_gt_token = efn.generics.gt_token;
            let self_type = efn.self_type().unwrap();
            let function = expand_cxx_function_shim(efn, types);
            tokens.extend(quote! {
                #self_type_cfg_attrs
                #impl_token #impl_lt_token #(#impl_lifetimes),* #impl_gt_token #self_type #self_lt_token #(#self_type_lifetimes),* #self_gt_token {
                    #function
                }
            });
        }
    }

    for ((impl_lifetimes, self_type_lifetimes), functions) in &group_by_lifetimes {
        let functions = functions
            .iter()
            .map(|efn| expand_cxx_function_shim(efn, types));
        tokens.extend(quote! {
            #self_type_cfg_attrs
            impl <#(#impl_lifetimes),*> #self_type <#(#self_type_lifetimes),*> {
                #(#functions)*
            }
        });
    }

    tokens
}

fn expand_cxx_function_decl(efn: &ExternFn, types: &Types) -> TokenStream {
    let receiver = efn.receiver().into_iter().map(|receiver| {
        if receiver.native.is_some() || types.is_considered_improper_ctype(&receiver.ty) {
            if receiver.mutable {
                quote!(_: *mut ::cxx::core::ffi::c_void)
            } else {
                quote!(_: *const ::cxx::core::ffi::c_void)
            }
        } else {
            let receiver_type = receiver.ty();
            quote!(_: #receiver_type)
        }
    });
    let args = efn.args.iter().map(|arg| {
        let var = &arg.name.rust;
        let colon = arg.colon_token;
        let ty = expand_extern_type(&arg.ty, types, true);
        if arg.ty == RustString {
            quote!(#var #colon *const #ty)
        } else if let Type::RustVec(_) = arg.ty {
            quote!(#var #colon *const #ty)
        } else if let Type::Fn(_) = arg.ty {
            quote!(#var #colon ::cxx::private::FatFunction)
        } else if types.needs_indirect_abi(&arg.ty) {
            quote!(#var #colon *mut #ty)
        } else {
            quote!(#var #colon #ty)
        }
    });
    let all_args = receiver.chain(args);
    let ret = if efn.throws {
        quote!(-> ::cxx::private::Result)
    } else {
        expand_extern_return_type(efn, types, true, efn.lang)
    };
    let mut outparam = None;
    if indirect_return(efn, types, efn.lang) {
        let ret = expand_extern_type(efn.ret.as_ref().unwrap(), types, true);
        outparam = Some(quote!(__return: *mut #ret));
    }
    let link_name = mangle::extern_fn(efn, types);
    let local_name = format_ident!("__{}", efn.name.rust);
    let lt_token = efn.generics.lt_token.unwrap_or_default();
    let undeclared_lifetimes = efn.undeclared_lifetimes().into_iter();
    let declared_lifetimes = &efn.generics.params;
    let gt_token = efn.generics.gt_token.unwrap_or_default();
    quote! {
        #[link_name = #link_name]
        fn #local_name #lt_token #(#undeclared_lifetimes,)* #declared_lifetimes #gt_token(#(#all_args,)* #outparam) #ret;
    }
}

fn expand_cxx_function_shim(efn: &ExternFn, types: &Types) -> TokenStream {
    let doc = &efn.doc;
    let all_attrs = efn.attrs.all();
    let decl = expand_cxx_function_decl(efn, types);
    let this = format_ident!("__cxx_this", span = Span::mixed_site());
    let receiver = efn.receiver().into_iter().map(|receiver| {
        let var = receiver.var;
        if let Some(native) = &receiver.native {
            let ty = &receiver.ty;
            let lifetime = &receiver.lifetime;
            quote!(#this: ::cxx::#native<#lifetime,#ty>)
        } else if receiver.pinned {
            let colon = receiver.colon_token;
            let ty = receiver.ty_self();
            quote!(#var #colon #ty)
        } else {
            let ampersand = receiver.ampersand;
            let lifetime = &receiver.lifetime;
            let mutability = receiver.mutability;
            quote!(#ampersand #lifetime #mutability #var)
        }
    });
    let args = efn.args.iter().map(|arg| quote!(#arg));
    let all_args = receiver.chain(args);
    let ret = if efn.throws {
        let ok = match &efn.ret {
            Some(ret) => quote!(#ret),
            None => quote!(()),
        };
        quote!(-> ::cxx::core::result::Result<#ok, ::cxx::Exception>)
    } else {
        expand_return_type(&efn.ret)
    };
    let indirect_return = indirect_return(efn, types, efn.lang);
    let receiver_var = efn.receiver().into_iter().map(|receiver| {
        if receiver.native.is_some() {
            quote!(#this.as_ptr().cast())
        } else if types.is_considered_improper_ctype(&receiver.ty) {
            let var = receiver.var;
            let ty = &receiver.ty.rust;
            let resolve = types.resolve(ty);
            let lifetimes = resolve.generics.to_underscore_lifetimes();
            if receiver.pinned {
                quote!(::cxx::core::ptr::from_mut::<#ty #lifetimes>(::cxx::core::pin::Pin::into_inner_unchecked(#var)).cast::<::cxx::core::ffi::c_void>())
            } else if receiver.mutable {
                quote!(::cxx::core::ptr::from_mut::<#ty #lifetimes>(#var).cast::<::cxx::core::ffi::c_void>())
            } else {
                quote!(::cxx::core::ptr::from_ref::<#ty #lifetimes>(#var).cast::<::cxx::core::ffi::c_void>())
            }
        } else {
            receiver.var.to_token_stream()
        }
    });
    let arg_vars = efn.args.iter().map(|arg| {
        let var = &arg.name.rust;
        let span = var.span();
        match &arg.ty {
            Type::Ident(ident) if ident.rust == RustString => {
                quote_spanned!(span=> #var.as_mut_ptr().cast::<::cxx::private::RustString>().cast_const())
            }
            Type::RustBox(ty) => {
                if types.is_considered_improper_ctype(&ty.inner) {
                    quote_spanned!(span=> ::cxx::alloc::boxed::Box::into_raw(#var).cast())
                } else {
                    quote_spanned!(span=> ::cxx::alloc::boxed::Box::into_raw(#var))
                }
            }
            Type::UniquePtr(ty) => {
                if types.is_considered_improper_ctype(&ty.inner) {
                    quote_spanned!(span=> ::cxx::UniquePtr::into_raw(#var).cast())
                } else {
                    quote_spanned!(span=> ::cxx::UniquePtr::into_raw(#var))
                }
            }
            Type::RustVec(_) => quote_spanned!(span=> #var.as_mut_ptr().cast::<::cxx::private::RustVec<_>>().cast_const()),
            Type::Ref(ty) => match &ty.inner {
                Type::Ident(ident) if ident.rust == RustString => match ty.mutable {
                    false => quote_spanned!(span=> ::cxx::private::RustString::from_ref(#var)),
                    true => quote_spanned!(span=> ::cxx::private::RustString::from_mut(#var)),
                },
                Type::RustVec(_) => match ty.mutable {
                    false => quote_spanned!(span=> ::cxx::private::RustVec::from_ref(#var)),
                    true => quote_spanned!(span=> ::cxx::private::RustVec::from_mut(#var)),
                },
                inner if types.is_considered_improper_ctype(inner) => {
                    let var = match ty.pinned {
                        false => quote!(#var),
                        true => quote_spanned!(span=> ::cxx::core::pin::Pin::into_inner_unchecked(#var)),
                    };
                    match ty.mutable {
                        false => {
                            quote_spanned!(span=> ::cxx::core::ptr::from_ref::<#inner>(#var).cast::<::cxx::core::ffi::c_void>())
                        }
                        true => quote_spanned!(span=> ::cxx::core::ptr::from_mut::<#inner>(#var).cast::<::cxx::core::ffi::c_void>()),
                    }
                }
                _ => quote!(#var),
            },
            Type::Ptr(ty) => {
                if types.is_considered_improper_ctype(&ty.inner) {
                    quote_spanned!(span=> #var.cast())
                } else {
                    quote!(#var)
                }
            }
            Type::Str(_) => quote_spanned!(span=> ::cxx::private::RustStr::from(#var)),
            ty if ty.string_view().is_some() => quote_spanned!(span=> ::cxx::private::ViewRepr::from_view(#var)),
            Type::NativeRef(r) => native_to_ptr(r, quote_spanned!(span=> #var)),
            Type::Span(_) => quote_spanned!(span=> ::cxx::private::SpanRepr::from(#var)),
            Type::SliceRef(ty) => match ty.mutable {
                false => quote_spanned!(span=> ::cxx::private::RustSlice::from_ref(#var)),
                true => quote_spanned!(span=> ::cxx::private::RustSlice::from_mut(#var)),
            },
            ty if types.needs_indirect_abi(ty) => quote_spanned!(span=> #var.as_mut_ptr()),
            _ => quote!(#var),
        }
    });
    let vars = receiver_var.chain(arg_vars);
    let trampolines = efn
        .args
        .iter()
        .filter_map(|arg| {
            if let Type::Fn(f) = &arg.ty {
                let var = &arg.name;
                Some(expand_function_pointer_trampoline(efn, var, f, types))
            } else {
                None
            }
        })
        .collect::<TokenStream>();
    let mut setup = efn
        .args
        .iter()
        .filter(|arg| types.needs_indirect_abi(&arg.ty))
        .map(|arg| {
            let var = &arg.name.rust;
            let span = var.span();
            let value = match &arg.ty {
                Type::Apply(_) => encode_value(&arg.ty, quote!(#var)),
                _ => quote!(#var),
            };
            // These are arguments for which C++ has taken ownership of the data
            // behind the mut reference it received.
            quote_spanned! {span=>
                let mut #var = ::cxx::core::mem::MaybeUninit::new(#value);
            }
        })
        .collect::<TokenStream>();
    let local_name = format_ident!("__{}", efn.name.rust);
    let span = efn.semi_token.span;
    let call = if indirect_return {
        let ret = expand_extern_type(efn.ret.as_ref().unwrap(), types, true);
        setup.extend(quote_spanned! {span=>
            let mut __return = ::cxx::core::mem::MaybeUninit::<#ret>::uninit();
        });
        setup.extend(if efn.throws {
            quote_spanned! {span=>
                #local_name(#(#vars,)* __return.as_mut_ptr()).exception()?;
            }
        } else {
            quote_spanned! {span=>
                #local_name(#(#vars,)* __return.as_mut_ptr());
            }
        });
        quote_spanned!(span=> __return.assume_init())
    } else if efn.throws {
        quote_spanned! {span=>
            #local_name(#(#vars),*).exception()
        }
    } else {
        quote_spanned! {span=>
            #local_name(#(#vars),*)
        }
    };
    let mut expr;
    if let Some(ret) = &efn.ret {
        expr = match ret {
            Type::NativeRef(r) => native_from_ptr(r, call),
            Type::Apply(_) => decode_value(ret, call),
            Type::Ident(ident) if ident.rust == RustString => {
                quote_spanned!(span=> #call.into_string())
            }
            Type::RustBox(ty) => {
                if types.is_considered_improper_ctype(&ty.inner) {
                    quote_spanned!(span=> ::cxx::alloc::boxed::Box::from_raw(#call.cast()))
                } else {
                    quote_spanned!(span=> ::cxx::alloc::boxed::Box::from_raw(#call))
                }
            }
            Type::RustVec(_) => {
                quote_spanned!(span=> #call.into_vec())
            }
            Type::UniquePtr(ty) => {
                if types.is_considered_improper_ctype(&ty.inner) {
                    quote_spanned!(span=> ::cxx::UniquePtr::from_raw(#call.cast()))
                } else {
                    quote_spanned!(span=> ::cxx::UniquePtr::from_raw(#call))
                }
            }
            Type::Ref(ty) => match &ty.inner {
                Type::Ident(ident) if ident.rust == RustString => match ty.mutable {
                    false => quote_spanned!(span=> #call.as_string()),
                    true => quote_spanned!(span=> #call.as_mut_string()),
                },
                Type::RustVec(_) => match ty.mutable {
                    false => quote_spanned!(span=> #call.as_vec()),
                    true => quote_spanned!(span=> #call.as_mut_vec()),
                },
                inner if types.is_considered_improper_ctype(inner) => {
                    let mutability = ty.mutability;
                    let deref_mut = quote_spanned!(span=> &#mutability *#call.cast());
                    match ty.pinned {
                        false => deref_mut,
                        true => {
                            quote_spanned!(span=> ::cxx::core::pin::Pin::new_unchecked(#deref_mut))
                        }
                    }
                }
                _ => call,
            },
            Type::Ptr(ty) => {
                if types.is_considered_improper_ctype(&ty.inner) {
                    quote_spanned!(span=> #call.cast())
                } else {
                    call
                }
            }
            Type::Str(_) => quote_spanned!(span=> #call.as_str()),
            ty if ty.string_view().is_some() => quote_spanned!(span=> #call.into_view()),
            Type::Span(_) => quote_spanned!(span=> #call.into_span()),
            Type::SliceRef(slice) => {
                let inner = &slice.inner;
                match slice.mutable {
                    false => quote_spanned!(span=> #call.as_slice::<#inner>()),
                    true => quote_spanned!(span=> #call.as_mut_slice::<#inner>()),
                }
            }
            _ => call,
        };
        if efn.throws {
            expr = quote_spanned!(span=> ::cxx::core::result::Result::Ok(#expr));
        }
    } else if efn.throws {
        expr = call;
    } else {
        expr = quote! { #call; };
    }
    let dispatch = quote_spanned!(span=> unsafe { #setup #expr });
    let visibility = efn.visibility;
    let unsafety = &efn.unsafety;
    let fn_token = efn.fn_token;
    let ident = &efn.name.rust;
    let lt_token = efn.generics.lt_token;
    let lifetimes = {
        let mut self_type_lifetimes = UnorderedSet::new();
        if let FnKind::Method(receiver) = &efn.kind
            && receiver.native.is_none()
        {
            self_type_lifetimes.extend(&receiver.ty.generics.lifetimes);
        }
        efn.generics
            .params
            .pairs()
            .filter(move |param| match param.value() {
                GenericParam::Lifetime(param) => !self_type_lifetimes.contains(&param.lifetime),
                GenericParam::Type(_) | GenericParam::Const(_) => unreachable!(),
            })
    };
    let gt_token = efn.generics.gt_token;
    let arg_list = quote_spanned!(efn.paren_token.span=> (#(#all_args,)*));
    let calling_conv = match efn.lang {
        Lang::Cxx => quote_spanned!(span=> "C"),
        Lang::CxxUnwind => quote_spanned!(span=> "C-unwind"),
        Lang::Rust => unreachable!(),
    };
    quote_spanned! {span=>
        #doc
        #all_attrs
        #visibility #unsafety #fn_token #ident #lt_token #(#lifetimes)* #gt_token #arg_list #ret {
            unsafe extern #calling_conv {
                #decl
            }
            #trampolines
            #dispatch
        }
    }
}

fn expand_function_pointer_trampoline(
    efn: &ExternFn,
    var: &Pair,
    sig: &Signature,
    types: &Types,
) -> TokenStream {
    let c_trampoline = mangle::c_trampoline(efn, var, types);
    let r_trampoline = mangle::r_trampoline(efn, var, types);
    let local_name = parse_quote!(__);
    let prevent_unwind_label = format!("::{}::{}", efn.name.rust, var.rust);
    let body_span = efn.semi_token.span;
    let shim = expand_rust_function_shim_impl(
        sig,
        types,
        &r_trampoline,
        local_name,
        prevent_unwind_label,
        None,
        Some(&efn.generics),
        &efn.attrs,
        body_span,
    );
    let calling_conv = match efn.lang {
        Lang::Cxx => "C",
        Lang::CxxUnwind => "C-unwind",
        Lang::Rust => unreachable!(),
    };
    let var = &var.rust;

    quote! {
        let #var = ::cxx::private::FatFunction {
            trampoline: {
                unsafe extern #calling_conv {
                    #[link_name = #c_trampoline]
                    fn trampoline();
                }
                #shim
                trampoline as ::cxx::core::primitive::usize as *const ::cxx::core::ffi::c_void
            },
            ptr: #var as ::cxx::core::primitive::usize as *const ::cxx::core::ffi::c_void,
        };
    }
}

fn expand_rust_type_import(ety: &ExternType) -> TokenStream {
    let ident = &ety.name.rust;
    let all_attrs = ety.attrs.all();
    let span = ident.span();

    quote_spanned! {span=>
        #all_attrs
        use super::#ident;
    }
}

fn expand_rust_type_impl(ety: &ExternType) -> TokenStream {
    let ident = &ety.name.rust;
    let generics = &ety.generics;
    let cfg_and_lint_attrs = ety.attrs.cfg_and_lint();
    let span = ident.span();
    let unsafe_impl = quote_spanned!(ety.type_token.span=> unsafe impl);

    let mut impls = quote_spanned! {span=>
        #cfg_and_lint_attrs
        #[automatically_derived]
        #[doc(hidden)]
        #unsafe_impl #generics ::cxx::private::RustType for #ident #generics {}
    };

    for derive in &ety.derives {
        if derive.what == Trait::ExternType {
            let type_id = type_id(&ety.name);
            let span = derive.span;
            impls.extend(quote_spanned! {span=>
                #cfg_and_lint_attrs
                #[automatically_derived]
                unsafe impl #generics ::cxx::ExternType for #ident #generics {
                    #[allow(unused_attributes)] // incorrect lint
                    #[doc(hidden)]
                    type Id = #type_id;
                    type Kind = ::cxx::kind::Opaque;
                }
            });
        }
    }

    impls
}

fn expand_rust_type_assert_unpin(ety: &ExternType, types: &Types) -> TokenStream {
    let ident = &ety.name.rust;
    let cfg_and_lint_attrs = ety.attrs.cfg_and_lint();

    let resolve = types.resolve(ident);
    let lifetimes = resolve.generics.to_underscore_lifetimes();

    quote_spanned! {ident.span()=>
        #cfg_and_lint_attrs
        const _: fn() = ::cxx::private::require_unpin::<#ident #lifetimes>;
    }
}

fn expand_rust_type_layout(ety: &ExternType, types: &Types) -> TokenStream {
    // Rustc will render as follows if not sized:
    //
    //     type TheirType;
    //     -----^^^^^^^^^-
    //     |    |
    //     |    doesn't have a size known at compile-time
    //     required by this bound in `__AssertSized`

    let ident = &ety.name.rust;
    let cfg_and_lint_attrs = ety.attrs.cfg_and_lint();
    let begin_span = Token![::](ety.type_token.span);
    let sized = quote_spanned! {ety.semi_token.span=>
        #begin_span cxx::core::marker::Sized
    };

    let link_sizeof = mangle::operator(&ety.name, "sizeof");
    let link_alignof = mangle::operator(&ety.name, "alignof");

    let local_sizeof = format_ident!("__sizeof_{}", ety.name.rust);
    let local_alignof = format_ident!("__alignof_{}", ety.name.rust);

    let resolve = types.resolve(ident);
    let lifetimes = resolve.generics.to_underscore_lifetimes();

    quote_spanned! {ident.span()=>
        #cfg_and_lint_attrs
        {
            #[doc(hidden)]
            #[allow(clippy::needless_maybe_sized)]
            fn __AssertSized<T: ?#sized + #sized>() -> ::cxx::core::alloc::Layout {
                ::cxx::core::alloc::Layout::new::<T>()
            }
            #[doc(hidden)]
            #[unsafe(export_name = #link_sizeof)]
            extern "C" fn #local_sizeof() -> ::cxx::core::primitive::usize {
                __AssertSized::<#ident #lifetimes>().size()
            }
            #[doc(hidden)]
            #[unsafe(export_name = #link_alignof)]
            extern "C" fn #local_alignof() -> ::cxx::core::primitive::usize {
                __AssertSized::<#ident #lifetimes>().align()
            }
        }
    }
}

fn expand_forbid(impls: TokenStream) -> TokenStream {
    quote! {
        mod forbid {
            pub trait Drop {}
            #[automatically_derived]
            #[allow(drop_bounds)]
            impl<T: ?::cxx::core::marker::Sized + ::cxx::core::ops::Drop> self::Drop for T {}
            #impls
        }
    }
}

fn expand_rust_function_shim(efn: &ExternFn, types: &Types) -> TokenStream {
    let link_name = mangle::extern_fn(efn, types);
    let local_name = match efn.self_type() {
        None => format_ident!("__{}", efn.name.rust),
        Some(self_type) => format_ident!("__{}__{}", self_type, efn.name.rust),
    };
    let prevent_unwind_label = match efn.self_type() {
        None => format!("::{}", efn.name.rust),
        Some(self_type) => format!("::{}::{}", self_type, efn.name.rust),
    };
    let invoke = Some(&efn.name.rust);
    let body_span = efn.semi_token.span;
    expand_rust_function_shim_impl(
        efn,
        types,
        &link_name,
        local_name,
        prevent_unwind_label,
        invoke,
        None,
        &efn.attrs,
        body_span,
    )
}

fn expand_rust_function_shim_impl(
    sig: &Signature,
    types: &Types,
    link_name: &Symbol,
    local_name: Ident,
    prevent_unwind_label: String,
    invoke: Option<&Ident>,
    outer_generics: Option<&Generics>,
    attrs: &OtherAttrs,
    body_span: Span,
) -> TokenStream {
    let all_attrs = attrs.all();
    let generics = outer_generics.unwrap_or(&sig.generics);
    let receiver_var = sig
        .receiver()
        .map(|receiver| quote_spanned!(receiver.var.span=> __self));
    let receiver = sig.receiver().map(|receiver| {
        let colon = receiver.colon_token;
        let receiver_type = receiver.ty();
        quote!(#receiver_var #colon #receiver_type)
    });
    let args = sig.args.iter().map(|arg| {
        let var = &arg.name.rust;
        let colon = arg.colon_token;
        let ty = expand_extern_type(&arg.ty, types, false);
        if types.needs_indirect_abi(&arg.ty) {
            quote!(#var #colon *mut #ty)
        } else {
            quote!(#var #colon #ty)
        }
    });
    let all_args = receiver.into_iter().chain(args);

    let mut requires_unsafe = false;
    let arg_vars = sig.args.iter().map(|arg| {
        let var = &arg.name.rust;
        let span = var.span();
        match &arg.ty {
            Type::Ident(i) if i.rust == RustString => {
                requires_unsafe = true;
                quote_spanned!(span=> ::cxx::core::mem::take((*#var).as_mut_string()))
            }
            Type::RustBox(_) => {
                requires_unsafe = true;
                quote_spanned!(span=> ::cxx::alloc::boxed::Box::from_raw(#var))
            }
            Type::RustVec(_) => {
                requires_unsafe = true;
                quote_spanned!(span=> ::cxx::core::mem::take((*#var).as_mut_vec()))
            }
            Type::UniquePtr(_) => {
                requires_unsafe = true;
                quote_spanned!(span=> ::cxx::UniquePtr::from_raw(#var))
            }
            Type::Ref(ty) => match &ty.inner {
                Type::Ident(i) if i.rust == RustString => match ty.mutable {
                    false => quote_spanned!(span=> #var.as_string()),
                    true => quote_spanned!(span=> #var.as_mut_string()),
                },
                Type::RustVec(_) => match ty.mutable {
                    false => quote_spanned!(span=> #var.as_vec()),
                    true => quote_spanned!(span=> #var.as_mut_vec()),
                },
                _ => quote!(#var),
            },
            Type::Str(_) => {
                requires_unsafe = true;
                quote_spanned!(span=> #var.as_str())
            }
            Type::NativeRef(r) => {
                requires_unsafe = true;
                native_from_ptr(r, quote!(#var))
            }
            Type::Span(_) => {
                requires_unsafe = true;
                quote_spanned!(span=> #var.into_span())
            }
            ty if ty.string_view().is_some() => {
                requires_unsafe = true;
                quote_spanned!(span=> #var.into_view())
            }
            Type::SliceRef(slice) => {
                requires_unsafe = true;
                let inner = &slice.inner;
                match slice.mutable {
                    false => quote_spanned!(span=> #var.as_slice::<#inner>()),
                    true => quote_spanned!(span=> #var.as_mut_slice::<#inner>()),
                }
            }
            Type::Apply(_) => {
                requires_unsafe = true;
                decode_value(&arg.ty, quote!(::cxx::core::ptr::read(#var)))
            }
            ty if types.needs_indirect_abi(ty) => {
                requires_unsafe = true;
                quote_spanned!(span=> ::cxx::core::ptr::read(#var))
            }
            _ => quote!(#var),
        }
    });
    let vars: Vec<_> = receiver_var.into_iter().chain(arg_vars).collect();

    let mut requires_closure;
    let mut call = match invoke {
        Some(_) => {
            requires_closure = false;
            quote!(#local_name)
        }
        None => {
            requires_closure = true;
            requires_unsafe = true;
            quote!(::cxx::core::mem::transmute::<*const (), #sig>(__extern))
        }
    };
    requires_closure |= !vars.is_empty();
    call.extend(quote! { (#(#vars),*) });

    let wrap_super = invoke.map(|invoke| {
        // If the wrapper function is being passed directly to prevent_unwind,
        // it must implement `FnOnce() -> R` and cannot be an unsafe fn.
        let unsafety = sig.unsafety.filter(|_| requires_closure);
        expand_rust_function_shim_super(sig, &local_name, invoke, unsafety)
    });

    let span = body_span;
    let conversion = sig.ret.as_ref().and_then(|ret| match ret {
        Type::Apply(_) => {
            let encoded = encode_value(ret, quote!(__v));
            Some(quote!((|__v: #ret| #encoded)))
        }
        Type::Ident(ident) if ident.rust == RustString => {
            Some(quote_spanned!(span=> ::cxx::private::RustString::from))
        }
        Type::RustBox(_) => Some(quote_spanned!(span=> ::cxx::alloc::boxed::Box::into_raw)),
        Type::RustVec(_) => Some(quote_spanned!(span=> ::cxx::private::RustVec::from)),
        Type::UniquePtr(_) => Some(quote_spanned!(span=> ::cxx::UniquePtr::into_raw)),
        Type::Ref(ty) => match &ty.inner {
            Type::Ident(ident) if ident.rust == RustString => match ty.mutable {
                false => Some(quote_spanned!(span=> ::cxx::private::RustString::from_ref)),
                true => Some(quote_spanned!(span=> ::cxx::private::RustString::from_mut)),
            },
            Type::RustVec(_) => match ty.mutable {
                false => Some(quote_spanned!(span=> ::cxx::private::RustVec::from_ref)),
                true => Some(quote_spanned!(span=> ::cxx::private::RustVec::from_mut)),
            },
            _ => None,
        },
        Type::NativeRef(r) => {
            let convert = native_to_ptr(r, quote!(__r));
            if sig.throws {
                Some(quote_spanned!(span=> |__r: #ret| #convert))
            } else {
                Some(quote_spanned!(span=> (|__r: #ret| #convert)))
            }
        }
        Type::Span(_) => Some(quote_spanned!(span=> ::cxx::private::SpanRepr::from)),
        Type::Str(_) => Some(quote_spanned!(span=> ::cxx::private::RustStr::from)),
        ty if ty.string_view().is_some() => {
            Some(quote_spanned!(span=> ::cxx::private::ViewRepr::from_view))
        }
        Type::SliceRef(ty) => match ty.mutable {
            false => Some(quote_spanned!(span=> ::cxx::private::RustSlice::from_ref)),
            true => Some(quote_spanned!(span=> ::cxx::private::RustSlice::from_mut)),
        },
        _ => None,
    });

    let mut expr = match conversion {
        None => call,
        Some(conversion) if !sig.throws => {
            requires_closure = true;
            quote_spanned!(span=> #conversion(#call))
        }
        Some(conversion) => {
            requires_closure = true;
            quote_spanned!(span=> ::cxx::core::result::Result::map(#call, #conversion))
        }
    };

    let mut outparam = None;
    let indirect_return = indirect_return(sig, types, Lang::Rust);
    if indirect_return {
        let ret = expand_extern_type(sig.ret.as_ref().unwrap(), types, false);
        outparam = Some(quote_spanned!(span=> __return: *mut #ret,));
    }
    if sig.throws {
        let out = match sig.ret {
            Some(_) => quote_spanned!(span=> __return),
            None => quote_spanned!(span=> &mut ()),
        };
        requires_closure = true;
        requires_unsafe = true;
        expr = quote_spanned!(span=> ::cxx::private::r#try(#out, #expr));
    } else if indirect_return {
        requires_closure = true;
        requires_unsafe = true;
        expr = quote_spanned!(span=> ::cxx::core::ptr::write(__return, #expr));
    }

    if requires_unsafe {
        expr = quote_spanned!(span=> unsafe { #expr });
    }

    let closure = if requires_closure {
        quote_spanned!(span=> move || #expr)
    } else {
        quote!(#local_name)
    };

    expr = quote_spanned!(span=> ::cxx::private::prevent_unwind(__fn, #closure));

    let ret = if sig.throws {
        quote!(-> ::cxx::private::Result)
    } else {
        expand_extern_return_type(sig, types, false, Lang::Rust)
    };

    let pointer = match invoke {
        None => Some(quote_spanned!(span=> __extern: *const ())),
        Some(_) => None,
    };

    quote_spanned! {span=>
        #all_attrs
        #[doc(hidden)]
        #[unsafe(export_name = #link_name)]
        unsafe extern "C" fn #local_name #generics(#(#all_args,)* #outparam #pointer) #ret {
            let __fn = ::cxx::core::concat!(::cxx::core::module_path!(), #prevent_unwind_label);
            #wrap_super
            #expr
        }
    }
}

// A wrapper like `fn f(x: Arg) { super::f(x) }` just to ensure we have the
// accurate unsafety declaration and no problematic elided lifetimes.
fn expand_rust_function_shim_super(
    sig: &Signature,
    local_name: &Ident,
    invoke: &Ident,
    unsafety: Option<Token![unsafe]>,
) -> TokenStream {
    let generics = &sig.generics;

    let receiver_var = sig
        .receiver()
        .map(|receiver| Ident::new("__self", receiver.var.span));
    let receiver = sig.receiver().into_iter().map(|receiver| {
        let receiver_type = receiver.ty();
        quote!(#receiver_var: #receiver_type)
    });
    let args = sig.args.iter().map(|arg| quote!(#arg));
    let all_args = receiver.chain(args);

    let ret = if let Some((result, _langle, rangle)) = sig.throws_tokens {
        let ok = match &sig.ret {
            Some(ret) => quote!(#ret),
            None => quote!(()),
        };
        // Set spans that result in the `Result<...>` written by the user being
        // highlighted as the cause if their error type has no Display impl.
        let result_begin = quote_spanned!(result.span=> ::cxx::core::result::Result<#ok, impl);
        let result_end = quote_spanned!(rangle.span=> ::cxx::core::fmt::Display + use<>>);
        quote!(-> #result_begin #result_end)
    } else {
        expand_return_type(&sig.ret)
    };

    let arg_vars = sig.args.iter().map(|arg| &arg.name.rust);
    let vars = receiver_var.iter().chain(arg_vars);

    let span = invoke.span();
    let call = match sig.self_type() {
        None => quote_spanned!(span=> super::#invoke),
        Some(self_type) => quote_spanned!(span=> #self_type::#invoke),
    };

    let mut body = quote_spanned!(span=> #call(#(#vars,)*));
    let mut allow_unused_unsafe = None;
    if sig.unsafety.is_some() {
        body = quote_spanned!(span=> unsafe { #body });
        allow_unused_unsafe = Some(quote_spanned!(span=> #[allow(unused_unsafe)]));
    }

    quote_spanned! {span=>
        #allow_unused_unsafe
        #unsafety fn #local_name #generics(#(#all_args,)*) #ret {
            #body
        }
    }
}

fn expand_type_alias(alias: &TypeAlias) -> TokenStream {
    let doc = &alias.doc;
    let all_attrs = alias.attrs.all();
    let visibility = alias.visibility;
    let type_token = alias.type_token;
    let ident = &alias.name.rust;
    let generics = &alias.generics;
    let eq_token = alias.eq_token;
    let ty = &alias.ty;
    let semi_token = alias.semi_token;

    quote! {
        #doc
        #all_attrs
        #visibility #type_token #ident #generics #eq_token #ty #semi_token
    }
}

fn expand_type_alias_verify(alias: &TypeAlias, types: &Types) -> TokenStream {
    let cfg_and_lint_attrs = alias.attrs.cfg_and_lint();
    let ident = &alias.name.rust;
    let type_id = extern_type_id(types, &alias.name);
    let begin_span = alias.type_token.span;
    let end_span = alias.semi_token.span;
    let begin = quote_spanned!(begin_span=> ::cxx::private::verify_extern_type::<);
    let end = quote_spanned!(end_span=> >);

    let resolve = types.resolve(ident);
    let lifetimes = resolve.generics.to_underscore_lifetimes();

    let mut verify = quote! {
        #cfg_and_lint_attrs
        const _: fn() = #begin #ident #lifetimes, #type_id #end;
    };

    let mut require_unpin = false;
    let mut require_box = false;
    let mut require_vec = false;
    let mut require_extern_type_trivial = false;
    let mut require_rust_type_or_trivial = None;
    if let Some(reasons) = types.required_trivial.get(&alias.name.rust) {
        for reason in reasons {
            match reason {
                TrivialReason::BoxTarget { local: true }
                | TrivialReason::VecElement { local: true } => require_unpin = true,
                TrivialReason::BoxTarget { local: false } => require_box = true,
                TrivialReason::VecElement { local: false } => require_vec = true,
                TrivialReason::StructField(_)
                | TrivialReason::FunctionArgument(_)
                | TrivialReason::FunctionReturn(_) => require_extern_type_trivial = true,
                TrivialReason::SliceElement(slice) => require_rust_type_or_trivial = Some(slice),
            }
        }
    }

    'unpin: {
        if let Some(reason) = types.required_unpin.get(ident) {
            let ampersand;
            let reference_lifetime;
            let mutability;
            let mut inner;
            let generics;
            let shorthand;
            match reason {
                UnpinReason::Receiver(receiver) => {
                    ampersand = &receiver.ampersand;
                    reference_lifetime = &receiver.lifetime;
                    mutability = &receiver.mutability;
                    inner = receiver.ty.rust.clone();
                    generics = &receiver.ty.generics;
                    shorthand = receiver.shorthand;
                    if receiver.shorthand {
                        inner.set_span(receiver.var.span);
                    }
                }
                UnpinReason::Ref(mutable_reference) => {
                    ampersand = &mutable_reference.ampersand;
                    reference_lifetime = &mutable_reference.lifetime;
                    mutability = &mutable_reference.mutability;
                    let Type::Ident(inner_type) = &mutable_reference.inner else {
                        unreachable!();
                    };
                    inner = inner_type.rust.clone();
                    generics = &inner_type.generics;
                    shorthand = false;
                }
                UnpinReason::Slice(mutable_slice) => {
                    ampersand = &mutable_slice.ampersand;
                    mutability = &mutable_slice.mutability;
                    let inner = quote_spanned!(mutable_slice.bracket.span=> [#ident #lifetimes]);
                    let trait_name = format_ident!("SliceOfUnpin_{ident}");
                    let label = format!("requires `{ident}: Unpin`");
                    verify.extend(quote! {
                        #cfg_and_lint_attrs
                        let _ = {
                            #[diagnostic::on_unimplemented(
                                message = "mutable slice of pinned type is not supported",
                                label = #label,
                            )]
                            trait #trait_name {
                                fn check_unpin() {}
                            }
                            #[diagnostic::do_not_recommend]
                            impl<'a, T: ?::cxx::core::marker::Sized + ::cxx::core::marker::Unpin> #trait_name for &'a #mutability T {}
                            <#ampersand #mutability #inner as #trait_name>::check_unpin
                        };
                    });
                    require_unpin = false;
                    break 'unpin;
                }
            }
            let trait_name = format_ident!("ReferenceToUnpin_{ident}");
            let message =
                format!("mutable reference to C++ type requires a pin -- use Pin<&mut {ident}>");
            let label = {
                let mut label = Message::new();
                write!(label, "use `");
                if shorthand {
                    write!(label, "self: ");
                }
                write!(label, "Pin<&");
                if let Some(reference_lifetime) = reference_lifetime {
                    write!(label, "{reference_lifetime} ");
                }
                write!(label, "mut {ident}");
                if !generics.lifetimes.is_empty() {
                    write!(label, "<");
                    for (i, lifetime) in generics.lifetimes.iter().enumerate() {
                        if i > 0 {
                            write!(label, ", ");
                        }
                        write!(label, "{lifetime}");
                    }
                    write!(label, ">");
                } else if shorthand && !alias.generics.lifetimes.is_empty() {
                    write!(label, "<");
                    for i in 0..alias.generics.lifetimes.len() {
                        if i > 0 {
                            write!(label, ", ");
                        }
                        write!(label, "'_");
                    }
                    write!(label, ">");
                }
                write!(label, ">`");
                label
            };
            let lifetimes = generics.to_underscore_lifetimes();
            verify.extend(quote! {
                #cfg_and_lint_attrs
                let _ = {
                    #[diagnostic::on_unimplemented(message = #message, label = #label)]
                    trait #trait_name {
                        fn check_unpin() {}
                    }
                    #[diagnostic::do_not_recommend]
                    impl<'a, T: ?::cxx::core::marker::Sized + ::cxx::core::marker::Unpin> #trait_name for &'a mut T {}
                    <#ampersand #mutability #inner #lifetimes as #trait_name>::check_unpin
                };
            });
            require_unpin = false;
        }
    }

    if require_unpin {
        verify.extend(quote! {
            #cfg_and_lint_attrs
            const _: fn() = ::cxx::private::require_unpin::<#ident #lifetimes>;
        });
    }

    if require_box {
        verify.extend(quote! {
            #cfg_and_lint_attrs
            const _: fn() = ::cxx::private::require_box::<#ident #lifetimes>;
        });
    }

    if require_vec {
        verify.extend(quote! {
            #cfg_and_lint_attrs
            const _: fn() = ::cxx::private::require_vec::<#ident #lifetimes>;
        });
    }

    if require_extern_type_trivial {
        let begin = quote_spanned!(begin_span=> ::cxx::private::verify_extern_kind::<);
        verify.extend(quote! {
            #cfg_and_lint_attrs
            const _: fn() = #begin #ident #lifetimes, ::cxx::kind::Trivial #end;
        });
    } else if let Some(slice_type) = require_rust_type_or_trivial {
        let ampersand = &slice_type.ampersand;
        let mutability = &slice_type.mutability;
        let inner = quote_spanned!(slice_type.bracket.span.join()=> [#ident #lifetimes]);
        verify.extend(quote! {
            #cfg_and_lint_attrs
            let _ = || ::cxx::private::with::<#ident #lifetimes>().check_slice::<#ampersand #mutability #inner>();
        });
    }

    verify
}

fn type_id(name: &Pair) -> TokenStream {
    let namespace_segments = name.namespace.iter();
    let mut segments = Vec::with_capacity(namespace_segments.len() + 1);
    segments.extend(namespace_segments.cloned());
    segments.push(Ident::new(&name.cxx.to_string(), Span::call_site()));
    let qualified = QualifiedName { segments };
    crate::type_id::expand(Crate::Cxx, qualified)
}

// The identity of an extern type declared under `name`: a template instance
// is identified by the template expression, any other type by its C++ name.
fn extern_type_id(types: &Types, name: &Pair) -> TokenStream {
    let Some(&index) = types.instance_index.get(&name.rust) else {
        return type_id(name);
    };
    instance_id(&types.instances[index])
}

fn instance_id(node: &NativeType) -> TokenStream {
    let segments = node
        .name
        .iter()
        .map(|s| Ident::new(s, Span::call_site()))
        .collect();
    let name = crate::type_id::expand(Crate::Cxx, QualifiedName { segments });
    if node.args.is_empty() {
        crate::type_id::expand_argument(name)
    } else {
        let mut args: Vec<_> = node.args.iter().map(instance_id).collect();
        if let Some(n) = node.extent {
            args.push(quote!([(); #n]));
        }
        crate::type_id::expand_instance(name, args)
    }
}

fn expand_rust_box(
    key: &NamedImplKey,
    types: &Types,
    conditional_impl: &ConditionalImpl,
) -> TokenStream {
    let link_prefix = format!("cxxbridge1$box${}$", key.symbol);
    let link_alloc = format!("{}alloc", link_prefix);
    let link_dealloc = format!("{}dealloc", link_prefix);
    let link_drop = format!("{}drop", link_prefix);

    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);
    let prevent_unwind_type_label = generics::format_for_prevent_unwind_label(key.inner);

    quote_spanned!(end_span=> {
        #cfg
        #[automatically_derived]
        #[doc(hidden)]
        #unsafe_token impl #impl_generics ::cxx::private::ImplBox for #inner_with_generics {}

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_alloc)]
        unsafe extern "C" fn __alloc #impl_generics() -> *mut ::cxx::core::mem::MaybeUninit<#inner_with_generics> {
            // No prevent_unwind: the global allocator is not allowed to panic.
            ::cxx::alloc::boxed::Box::into_raw(::cxx::alloc::boxed::Box::new_uninit())
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_dealloc)]
        unsafe extern "C" fn __dealloc #impl_generics(ptr: *mut ::cxx::core::mem::MaybeUninit<#inner_with_generics>) {
            // No prevent_unwind: the global allocator is not allowed to panic.
            let _ = unsafe { ::cxx::alloc::boxed::Box::from_raw(ptr) };
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_drop)]
        unsafe extern "C" fn __drop #impl_generics(this: *mut ::cxx::alloc::boxed::Box<#inner_with_generics>) {
            let __fn = ::cxx::core::concat!("<", #prevent_unwind_type_label, " as Drop>::drop");
            ::cxx::private::prevent_unwind(__fn, || unsafe { ::cxx::core::ptr::drop_in_place(this) });
        }
    })
}

fn expand_rust_vec(
    key: &NamedImplKey,
    types: &Types,
    conditional_impl: &ConditionalImpl,
) -> TokenStream {
    let link_prefix = format!("cxxbridge1$rust_vec${}$", key.symbol);
    let link_new = format!("{}new", link_prefix);
    let link_drop = format!("{}drop", link_prefix);
    let link_len = format!("{}len", link_prefix);
    let link_capacity = format!("{}capacity", link_prefix);
    let link_data_const = format!("{}data_const", link_prefix);
    let link_data_mut = format!("{}data_mut", link_prefix);
    let link_reserve_total = format!("{}reserve_total", link_prefix);
    let link_set_len = format!("{}set_len", link_prefix);
    let link_truncate = format!("{}truncate", link_prefix);

    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);
    let prevent_unwind_type_label = generics::format_for_prevent_unwind_label(key.inner);

    quote_spanned!(end_span=> {
        #cfg
        #[automatically_derived]
        #[doc(hidden)]
        #unsafe_token impl #impl_generics ::cxx::private::ImplVec for #inner_with_generics {}

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_new)]
        unsafe extern "C" fn __new #impl_generics(this: *mut ::cxx::private::RustVec<#inner_with_generics>) {
            // No prevent_unwind: cannot panic.
            unsafe {
                ::cxx::core::ptr::write(this, ::cxx::private::RustVec::new());
            }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_drop)]
        unsafe extern "C" fn __drop #impl_generics(this: *mut ::cxx::private::RustVec<#inner_with_generics>) {
            let __fn = ::cxx::core::concat!("<", #prevent_unwind_type_label, " as Drop>::drop");
            ::cxx::private::prevent_unwind(
                __fn,
                || unsafe { ::cxx::core::ptr::drop_in_place(this) },
            );
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_len)]
        unsafe extern "C" fn __len #impl_generics(this: *const ::cxx::private::RustVec<#inner_with_generics>) -> ::cxx::core::primitive::usize {
            // No prevent_unwind: cannot panic.
            unsafe { (*this).len() }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_capacity)]
        unsafe extern "C" fn __capacity #impl_generics(this: *const ::cxx::private::RustVec<#inner_with_generics>) -> ::cxx::core::primitive::usize {
            // No prevent_unwind: cannot panic.
            unsafe { (*this).capacity() }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_data_const)]
        unsafe extern "C" fn __data_const #impl_generics(this: *const ::cxx::private::RustVec<#inner_with_generics>) -> *const #inner_with_generics {
            // No prevent_unwind: cannot panic.
            unsafe { (*this).as_ptr() }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_data_mut)]
        unsafe extern "C" fn __data_mut #impl_generics(this: *mut ::cxx::private::RustVec<#inner_with_generics>) -> *mut #inner_with_generics {
            // No prevent_unwind: cannot panic.
            unsafe { (*this).as_mut_ptr() }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_reserve_total)]
        unsafe extern "C" fn __reserve_total #impl_generics(this: *mut ::cxx::private::RustVec<#inner_with_generics>, new_cap: ::cxx::core::primitive::usize) {
            // No prevent_unwind: the global allocator is not allowed to panic.
            unsafe {
                (*this).reserve_total(new_cap);
            }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_set_len)]
        unsafe extern "C" fn __set_len #impl_generics(this: *mut ::cxx::private::RustVec<#inner_with_generics>, len: ::cxx::core::primitive::usize) {
            // No prevent_unwind: cannot panic.
            unsafe {
                (*this).set_len(len);
            }
        }

        #cfg
        #[doc(hidden)]
        #[unsafe(export_name = #link_truncate)]
        unsafe extern "C" fn __truncate #impl_generics(this: *mut ::cxx::private::RustVec<#inner_with_generics>, len: ::cxx::core::primitive::usize) {
            let __fn = ::cxx::core::concat!("<", #prevent_unwind_type_label, " as Drop>::drop");
            ::cxx::private::prevent_unwind(
                __fn,
                || unsafe { (*this).truncate(len) },
            );
        }
    })
}

fn pointer_marker(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
) -> Option<TokenStream> {
    if key.outer.native_constructor()?.pointer == crate::syntax::PointerMode::Tagged {
        let marker = operation_marker(key, conditional, types);
        Some(quote!(<#marker>))
    } else {
        None
    }
}

fn expand_unique_ptr(
    key: &NamedImplKey,
    types: &Types,
    conditional_impl: &ConditionalImpl,
) -> TokenStream {
    let marker = pointer_marker(key, conditional_impl, types);
    let prefix = format!("cxxbridge1$unique_ptr${}$", key.symbol);
    let link_null = format!("{}null", prefix);
    let link_uninit = format!("{}uninit", prefix);
    let link_raw = format!("{}raw", prefix);
    let link_get = format!("{}get", prefix);
    let link_release = format!("{}release", prefix);
    let link_drop = format!("{}drop", prefix);

    let name = generics::concise_rust_name(key.inner);
    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let can_construct_from_value = types.is_maybe_trivial(key.inner);
    let new_method = if can_construct_from_value {
        Some(quote! {
            fn __new(value: Self) -> ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void> {
                unsafe extern "C" {
                    #[link_name = #link_uninit]
                    fn __uninit(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *mut ::cxx::core::ffi::c_void;
                }
                let mut repr = ::cxx::core::mem::MaybeUninit::uninit();
                unsafe {
                    __uninit(&raw mut repr).cast::<#inner_with_generics>().write(value);
                }
                repr
            }
        })
    } else {
        None
    };

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);

    quote_spanned! {end_span=>
        #cfg
        #[automatically_derived]
        #unsafe_token impl #impl_generics ::cxx::memory::UniquePtrTarget #marker for #inner_with_generics {
            fn __typename(f: &mut ::cxx::core::fmt::Formatter<'_>) -> ::cxx::core::fmt::Result {
                f.write_str(#name)
            }
            fn __null() -> ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void> {
                unsafe extern "C" {
                    #[link_name = #link_null]
                    fn __null(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>);
                }
                let mut repr = ::cxx::core::mem::MaybeUninit::uninit();
                unsafe {
                    __null(&raw mut repr);
                }
                repr
            }
            #new_method
            unsafe fn __raw(raw: *mut Self) -> ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void> {
                unsafe extern "C" {
                    #[link_name = #link_raw]
                    fn __raw(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>, raw: *mut ::cxx::core::ffi::c_void);
                }
                let mut repr = ::cxx::core::mem::MaybeUninit::uninit();
                unsafe {
                    __raw(&raw mut repr, raw.cast());
                }
                repr
            }
            unsafe fn __get(repr: ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *const Self {
                unsafe extern "C" {
                    #[link_name = #link_get]
                    fn __get(this: *const ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *const ::cxx::core::ffi::c_void;
                }
                unsafe { __get(&raw const repr).cast() }
            }
            unsafe fn __release(mut repr: ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *mut Self {
                unsafe extern "C" {
                    #[link_name = #link_release]
                    fn __release(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *mut ::cxx::core::ffi::c_void;
                }
                unsafe { __release(&raw mut repr).cast() }
            }
            unsafe fn __drop(mut repr: ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) {
                unsafe extern "C" {
                    #[link_name = #link_drop]
                    fn __drop(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>);
                }
                unsafe {
                    __drop(&raw mut repr);
                }
            }
        }
    }
}

fn expand_shared_ptr(
    key: &NamedImplKey,
    types: &Types,
    conditional_impl: &ConditionalImpl,
) -> TokenStream {
    let marker = pointer_marker(key, conditional_impl, types);
    let prefix = format!("cxxbridge1$shared_ptr${}$", key.symbol);
    let link_null = format!("{}null", prefix);
    let link_uninit = format!("{}uninit", prefix);
    let link_raw = format!("{}raw", prefix);
    let link_clone = format!("{}clone", prefix);
    let link_get = format!("{}get", prefix);
    let link_drop = format!("{}drop", prefix);

    let name = generics::concise_rust_name(key.inner);
    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let can_construct_from_value = types.is_maybe_trivial(key.inner);
    let new_method = if can_construct_from_value {
        Some(quote! {
            unsafe fn __new(value: Self, new: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_uninit]
                    fn __uninit(new: *mut ::cxx::core::ffi::c_void) -> *mut ::cxx::core::ffi::c_void;
                }
                unsafe {
                    __uninit(new).cast::<#inner_with_generics>().write(value);
                }
            }
        })
    } else {
        None
    };

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);

    let not_destructible_err = format!(
        "{} is not destructible",
        generics::concise_cxx_name(key.inner, types),
    );

    quote_spanned! {end_span=>
        #cfg
        #[automatically_derived]
        #unsafe_token impl #impl_generics ::cxx::memory::SharedPtrTarget #marker for #inner_with_generics {
            fn __typename(f: &mut ::cxx::core::fmt::Formatter<'_>) -> ::cxx::core::fmt::Result {
                f.write_str(#name)
            }
            unsafe fn __null(new: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_null]
                    fn __null(new: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __null(new);
                }
            }
            #new_method
            #[track_caller]
            unsafe fn __raw(new: *mut ::cxx::core::ffi::c_void, raw: *mut Self) {
                unsafe extern "C" {
                    #[link_name = #link_raw]
                    fn __raw(new: *const ::cxx::core::ffi::c_void, raw: *mut ::cxx::core::ffi::c_void) -> ::cxx::core::primitive::bool;
                }
                if !unsafe { __raw(new, raw.cast::<::cxx::core::ffi::c_void>()) } {
                    ::cxx::core::panic!(#not_destructible_err);
                }
            }
            unsafe fn __clone(this: *const ::cxx::core::ffi::c_void, new: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_clone]
                    fn __clone(this: *const ::cxx::core::ffi::c_void, new: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __clone(this, new);
                }
            }
            unsafe fn __get(this: *const ::cxx::core::ffi::c_void) -> *const Self {
                unsafe extern "C" {
                    #[link_name = #link_get]
                    fn __get(this: *const ::cxx::core::ffi::c_void) -> *const ::cxx::core::ffi::c_void;
                }
                unsafe { __get(this).cast() }
            }
            unsafe fn __drop(this: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_drop]
                    fn __drop(this: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __drop(this);
                }
            }
        }
    }
}

fn expand_weak_ptr(
    key: &NamedImplKey,
    types: &Types,
    conditional_impl: &ConditionalImpl,
) -> TokenStream {
    let marker = pointer_marker(key, conditional_impl, types);
    let prefix = format!("cxxbridge1$weak_ptr${}$", key.symbol);
    let link_null = format!("{}null", prefix);
    let link_clone = format!("{}clone", prefix);
    let link_downgrade = format!("{}downgrade", prefix);
    let link_upgrade = format!("{}upgrade", prefix);
    let link_drop = format!("{}drop", prefix);

    let name = generics::concise_rust_name(key.inner);
    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);

    quote_spanned! {end_span=>
        #cfg
        #[automatically_derived]
        #unsafe_token impl #impl_generics ::cxx::memory::WeakPtrTarget #marker for #inner_with_generics {
            fn __typename(f: &mut ::cxx::core::fmt::Formatter<'_>) -> ::cxx::core::fmt::Result {
                f.write_str(#name)
            }
            unsafe fn __null(new: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_null]
                    fn __null(new: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __null(new);
                }
            }
            unsafe fn __clone(this: *const ::cxx::core::ffi::c_void, new: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_clone]
                    fn __clone(this: *const ::cxx::core::ffi::c_void, new: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __clone(this, new);
                }
            }
            unsafe fn __downgrade(shared: *const ::cxx::core::ffi::c_void, weak: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_downgrade]
                    fn __downgrade(shared: *const ::cxx::core::ffi::c_void, weak: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __downgrade(shared, weak);
                }
            }
            unsafe fn __upgrade(weak: *const ::cxx::core::ffi::c_void, shared: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_upgrade]
                    fn __upgrade(weak: *const ::cxx::core::ffi::c_void, shared: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __upgrade(weak, shared);
                }
            }
            unsafe fn __drop(this: *mut ::cxx::core::ffi::c_void) {
                unsafe extern "C" {
                    #[link_name = #link_drop]
                    fn __drop(this: *mut ::cxx::core::ffi::c_void);
                }
                unsafe {
                    __drop(this);
                }
            }
        }
    }
}

fn expand_cxx_vector(
    key: &NamedImplKey,
    conditional_impl: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    let prefix = format!("cxxbridge1$std$vector${}$", key.symbol);
    let link_new = format!("{}new", prefix);
    let link_size = format!("{}size", prefix);
    let link_capacity = format!("{}capacity", prefix);
    let link_get_unchecked = format!("{}get_unchecked", prefix);
    let link_reserve = format!("{}reserve", prefix);
    let link_push_back = format!("{}push_back", prefix);
    let link_pop_back = format!("{}pop_back", prefix);
    let ownership = vector_unique_ptr(key, conditional_impl, types);
    let name = generics::concise_rust_name(key.inner);
    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);

    let can_pass_element_by_value = types.is_maybe_trivial(key.inner);
    let by_value_methods = if can_pass_element_by_value {
        Some(quote_spanned! {end_span=>
            unsafe fn __push_back(
                this: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<Self>>,
                value: &mut ::cxx::core::mem::ManuallyDrop<Self>,
            ) {
                unsafe extern "C" {
                    #[link_name = #link_push_back]
                    fn __push_back #impl_generics(
                        this: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<#inner_with_generics>>,
                        value: *mut ::cxx::core::ffi::c_void,
                    );
                }
                unsafe {
                    __push_back(
                        this,
                        ::cxx::core::ptr::from_mut::<::cxx::core::mem::ManuallyDrop<Self>>(value).cast::<::cxx::core::ffi::c_void>(),
                    );
                }
            }
            unsafe fn __pop_back(
                this: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<Self>>,
                out: &mut ::cxx::core::mem::MaybeUninit<Self>,
            ) {
                unsafe extern "C" {
                    #[link_name = #link_pop_back]
                    fn __pop_back #impl_generics(
                        this: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<#inner_with_generics>>,
                        out: *mut ::cxx::core::ffi::c_void,
                    );
                }
                unsafe {
                    __pop_back(
                        this,
                        ::cxx::core::ptr::from_mut::<::cxx::core::mem::MaybeUninit<Self>>(out).cast::<::cxx::core::ffi::c_void>(),
                    );
                }
            }
        })
    } else {
        None
    };

    let not_move_constructible_err = format!(
        "{} is not move constructible",
        generics::concise_cxx_name(key.inner, types),
    );

    quote_spanned! {end_span=>
        #cfg
        #[automatically_derived]
        #unsafe_token impl #impl_generics ::cxx::vector::VectorElement for #inner_with_generics {
            fn __typename(f: &mut ::cxx::core::fmt::Formatter<'_>) -> ::cxx::core::fmt::Result {
                f.write_str(#name)
            }
            fn __vector_new() -> *mut ::cxx::CxxVector<Self> {
                unsafe extern "C" {
                    #[link_name = #link_new]
                    fn __vector_new #impl_generics() -> *mut ::cxx::CxxVector<#inner_with_generics>;
                }
                unsafe { __vector_new() }
            }
            fn __vector_size(v: &::cxx::CxxVector<Self>) -> ::cxx::core::primitive::usize {
                unsafe extern "C" {
                    #[link_name = #link_size]
                    fn __vector_size #impl_generics(_: &::cxx::CxxVector<#inner_with_generics>) -> ::cxx::core::primitive::usize;
                }
                unsafe { __vector_size(v) }
            }
            fn __vector_capacity(v: &::cxx::CxxVector<Self>) -> ::cxx::core::primitive::usize {
                unsafe extern "C" {
                    #[link_name = #link_capacity]
                    fn __vector_capacity #impl_generics(_: &::cxx::CxxVector<#inner_with_generics>) -> ::cxx::core::primitive::usize;
                }
                unsafe { __vector_capacity(v) }
            }
            unsafe fn __get_unchecked(v: *mut ::cxx::CxxVector<Self>, pos: ::cxx::core::primitive::usize) -> *mut Self {
                unsafe extern "C" {
                    #[link_name = #link_get_unchecked]
                    fn __get_unchecked #impl_generics(
                        v: *mut ::cxx::CxxVector<#inner_with_generics>,
                        pos: ::cxx::core::primitive::usize,
                    ) -> *mut ::cxx::core::ffi::c_void;
                }
                unsafe { __get_unchecked(v, pos).cast::<Self>() }
            }
            unsafe fn __reserve(v: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<Self>>, new_cap: ::cxx::core::primitive::usize) {
                unsafe extern "C" {
                    #[link_name = #link_reserve]
                    fn __reserve #impl_generics(
                        v: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<#inner_with_generics>>,
                        new_cap: ::cxx::core::primitive::usize,
                    ) -> ::cxx::core::primitive::bool;
                }
                if !unsafe { __reserve(v, new_cap) } {
                    ::cxx::core::panic!(#not_move_constructible_err);
                }
            }
            #by_value_methods
            #ownership
        }
    }
}

fn vector_unique_ptr(
    key: &NamedImplKey,
    conditional_impl: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);
    let unique_ptr_prefix = format!("cxxbridge1$unique_ptr$std$vector${}$", key.symbol);
    let link_unique_ptr_null = format!("{}null", unique_ptr_prefix);
    let link_unique_ptr_raw = format!("{}raw", unique_ptr_prefix);
    let link_unique_ptr_get = format!("{}get", unique_ptr_prefix);
    let link_unique_ptr_release = format!("{}release", unique_ptr_prefix);
    let link_unique_ptr_drop = format!("{}drop", unique_ptr_prefix);

    quote_spanned! {key.end_span=>
        fn __unique_ptr_null() -> ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void> {
            unsafe extern "C" {
                #[link_name = #link_unique_ptr_null]
                fn __unique_ptr_null(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>);
            }
            let mut repr = ::cxx::core::mem::MaybeUninit::uninit();
            unsafe {
                __unique_ptr_null(&raw mut repr);
            }
            repr
        }
        unsafe fn __unique_ptr_raw(raw: *mut ::cxx::CxxVector<Self>) -> ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void> {
            unsafe extern "C" {
                #[link_name = #link_unique_ptr_raw]
                fn __unique_ptr_raw #impl_generics(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>, raw: *mut ::cxx::CxxVector<#inner_with_generics>);
            }
            let mut repr = ::cxx::core::mem::MaybeUninit::uninit();
            unsafe {
                __unique_ptr_raw(&raw mut repr, raw);
            }
            repr
        }
        unsafe fn __unique_ptr_get(repr: ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *const ::cxx::CxxVector<Self> {
            unsafe extern "C" {
                #[link_name = #link_unique_ptr_get]
                fn __unique_ptr_get #impl_generics(this: *const ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *const ::cxx::CxxVector<#inner_with_generics>;
            }
            unsafe { __unique_ptr_get(&raw const repr) }
        }
        unsafe fn __unique_ptr_release(mut repr: ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *mut ::cxx::CxxVector<Self> {
            unsafe extern "C" {
                #[link_name = #link_unique_ptr_release]
                fn __unique_ptr_release #impl_generics(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) -> *mut ::cxx::CxxVector<#inner_with_generics>;
            }
            unsafe { __unique_ptr_release(&raw mut repr) }
        }
        unsafe fn __unique_ptr_drop(mut repr: ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>) {
            unsafe extern "C" {
                #[link_name = #link_unique_ptr_drop]
                fn __unique_ptr_drop(this: *mut ::cxx::core::mem::MaybeUninit<*mut ::cxx::core::ffi::c_void>);
            }
            unsafe {
                __unique_ptr_drop(&raw mut repr);
            }
        }
    }
}

// Verify the exact operation at the import, even when no method is called.
// A provider for the same target with only a read is not a pointer owner.
fn expand_import_check(
    impl_key: &ImplKey,
    conditional: &ConditionalImpl,
    provider: &syn::Path,
) -> TokenStream {
    let key = impl_key.key();
    let cfg = conditional.cfg.into_attr();
    let node = key.outer.native_constructor().unwrap();
    let inner = &node.inner;
    let kind = node.pointer_kind();
    let mut export = TokenStream::new();
    let tag = if inner.leaf().is_atom() {
        let marker = node.standard_marker();
        if !matches!(impl_key, ImplKey::PointerRead(_)) {
            export = quote! { #cfg #[doc(hidden)] pub type #marker = #provider::#marker; };
        }
        quote!(#marker)
    } else if node.pointer != syntax::PointerMode::Default {
        let borrowed = node.pointer == syntax::PointerMode::Borrowed;
        quote!(<#inner as cxxbridgePointerTag<::cxx::memory::#kind, #borrowed>>::Tag)
    } else {
        quote!(#provider::cxxbridgeNativeOps)
    };
    let bound = match impl_key {
        ImplKey::UniquePtr(_) => quote!(::cxx::memory::UniquePtrTarget<#tag>),
        ImplKey::SharedPtr(_) => quote!(::cxx::memory::SharedPtrTarget<#tag>),
        ImplKey::WeakPtr(_) => quote!(::cxx::memory::WeakPtrTarget<#tag>),
        ImplKey::PointerRead(_) => quote!(::cxx::memory::PointerRead<::cxx::memory::#kind, #tag>),
        ImplKey::VectorRead(_) => quote!(::cxx::private::VectorRead<#tag>),
        ImplKey::CxxOptional(_) => quote!(::cxx::optional::OptionalElement<#tag>),
        _ => unreachable!(),
    };
    quote_spanned! {key.begin_span=>
        #export
        #cfg const _: () = {
            fn require_provider<T: #bound>() {}
            let _ = require_provider::<#inner>;
        };
    }
}

// The tag is a trait argument, never stored in the borrowed object. A local
// leaf satisfies coherence even if the element itself is a foreign generic.
fn operation_marker(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    if key.inner.leaf().native_application() {
        quote!(cxxbridgeNativeOps)
    } else if key.inner.leaf().is_atom() {
        key.outer
            .native_constructor()
            .unwrap()
            .standard_marker()
            .into_token_stream()
    } else {
        generics::resolved_leaf(key, conditional, types).into_token_stream()
    }
}

// Only Rust inspects Rust collections. The C ABI transports addresses and
// the owner stays borrowed throughout every synchronous callback.
fn expand_rust_container(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
    lookup: bool,
) -> TokenStream {
    let ty = key.outer;
    let Type::Apply(a) = ty else { unreachable!() };
    let cfg = conditional.cfg.into_attr();
    let marker = rust_read_marker(key, types);
    if let Some(provider) = types.imports.get(ty) {
        let lookup = (a.kind.lookup() && conditional.explicit_impl.is_some())
            .then(|| quote!(+ #provider::cxxbridgeLookup));
        return quote_spanned! {provider.segments[0].ident.span()=>
            #cfg const _: () = {
                fn check<T: ::cxx::private::RustRead<#provider::#marker> #lookup>() {}
                let _ = check::<#ty>;
            };
        };
    }
    let void = quote!(::cxx::core::ffi::c_void);
    let size = quote!(::cxx::core::primitive::usize);
    let k = &a.args[0];
    if lookup {
        let get = format!("{}$get", key.symbol);
        return quote! {
            #cfg const _: () = {
                #[unsafe(export_name = #get)]
                unsafe extern "C" fn lookup(this: *const #void, key: *const #void) -> *const #void {
                    ::cxx::private::prevent_unwind(#get, || unsafe {
                        let this = &*this.cast::<#ty>();
                        this.get(&*key.cast::<#k>()).map_or(::cxx::core::ptr::null(), |v| ::cxx::core::ptr::from_ref(v).cast())
                    })
                }
            };
        };
    }
    if a.kind == Kind::RustTuple {
        let project = format!("{}$field", key.symbol);
        let fields = a.args.iter().enumerate().map(|(i, _)| {
            let field = syn::Index::from(i);
            quote!(#i => ::cxx::core::ptr::from_ref(&this.#field).cast(),)
        });
        return quote! {
            #cfg impl ::cxx::private::RustRead<#marker> for #ty {}
            #cfg const _: () = {
                #[unsafe(export_name = #project)]
                unsafe extern "C" fn field(this: *const #void, i: #size) -> *const #void {
                    let this = unsafe { &*this.cast::<#ty>() };
                    match i { #(#fields)* _ => ::cxx::core::ptr::null() }
                }
            };
        };
    }
    let indexed = a.kind.sequence().then(|| {
        let field = format!("{}$field", key.symbol);
        let access = if a.kind == Kind::VecDeque {
            quote!(this.get(i))
        } else {
            quote!(this.iter().nth(i))
        };
        quote! {
            #[unsafe(export_name = #field)]
            unsafe extern "C" fn field(this: *const #void, i: #size) -> *const #void {
                let this = unsafe { &*this.cast::<#ty>() };
                #access.map_or(::cxx::core::ptr::null(), |v| ::cxx::core::ptr::from_ref(v).cast())
            }
        }
    });
    let len = format!("{}$len", key.symbol);
    let visit = format!("{}$visit", key.symbol);
    let each = if a.kind.set() || a.kind.sequence() {
        quote! { for value in &*this.cast::<#ty>() {
            callback(context, ::cxx::core::ptr::from_ref(value).cast(), ::cxx::core::ptr::null());
        }}
    } else {
        quote! { for (key, value) in &*this.cast::<#ty>() {
            callback(context, ::cxx::core::ptr::from_ref(key).cast(), ::cxx::core::ptr::from_ref(value).cast());
        }}
    };
    quote! {
        #cfg impl ::cxx::private::RustRead<#marker> for #ty {}
        #cfg const _: () = {
            #indexed
            #[unsafe(export_name = #len)]
            unsafe extern "C" fn len(this: *const #void) -> #size {
                unsafe { (&*this.cast::<#ty>()).len() }
            }
            #[unsafe(export_name = #visit)]
            unsafe extern "C" fn visit(this: *const #void, context: *mut #void, callback: unsafe extern "C" fn(*mut #void, *const #void, *const #void)) {
                ::cxx::private::prevent_unwind(#visit, || unsafe {
                    #each
                })
            }
        };
    }
}

fn expand_native_read(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    let ty = key.outer;
    let cfg = conditional.cfg.into_attr();
    let marker = native_read_marker(key, types);
    if let Some(provider) = types.imports.get(ty) {
        let Type::Apply(a) = ty else { unreachable!() };
        let lookup = (a.kind.lookup() && conditional.explicit_impl.is_some())
            .then(|| quote!(+ #provider::cxxbridgeLookup));
        let visit = (a.kind.lookup() || a.kind.sequence())
            .then(|| quote!(+ ::cxx::private::NativeVisit<#provider::#marker>));
        let mut fields = TokenStream::new();
        if matches!(a.kind, Kind::CxxTuple | Kind::CxxVariant) {
            for (i, arg) in a.args.iter().enumerate() {
                fields.extend(
                    quote!(+ ::cxx::private::NativeField<#provider::#marker, #i, Field = #arg>),
                );
            }
        }
        return quote_spanned! {provider.segments[0].ident.span()=>
            #cfg const _: () = {
                fn check<T: ::cxx::private::NativeRead<#provider::#marker> #lookup #visit #fields>() {}
                let _ = check::<#ty>;
            };
        };
    }
    let measure = format!("{}$measure", key.symbol);
    let project = format!("{}$project", key.symbol);
    let visit = format!("{}$visit", key.symbol);
    let void = quote!(::cxx::core::ffi::c_void);
    let size = quote!(::cxx::core::primitive::usize);
    let Type::Apply(a) = ty else { unreachable!() };
    let fields = if matches!(a.kind, Kind::CxxTuple | Kind::CxxVariant) {
        a.args
            .iter()
            .enumerate()
            .map(|(i, arg)| {
                quote! {
                    #cfg unsafe impl ::cxx::private::NativeField<#marker, #i> for #ty {
                        type Field = #arg;
                    }
                }
            })
            .collect::<TokenStream>()
    } else {
        TokenStream::new()
    };
    let visit_impl = (a.kind.lookup() || a.kind.sequence()).then(|| quote! {
        #cfg unsafe impl ::cxx::private::NativeVisit<#marker> for #ty {
            unsafe fn __visit(&self, ctx: *mut #void, callback: unsafe extern "C" fn(*mut #void, *const #void, *const #void)) {
                unsafe extern "C" {
                    #[link_name = #visit]
                    fn visit(this: *const #void, ctx: *mut #void, callback: unsafe extern "C" fn(*mut #void, *const #void, *const #void));
                }
                unsafe { visit(::cxx::core::ptr::from_ref(self).cast(), ctx, callback); }
            }
        }
    });
    quote! {
        #fields
        #visit_impl
        #cfg unsafe impl ::cxx::private::NativeRead<#marker> for #ty {
            fn __measure(&self) -> #size {
                unsafe extern "C" {
                    #[link_name = #measure]
                    fn measure(this: *const #void) -> #size;
                }
                unsafe { measure(::cxx::core::ptr::from_ref(self).cast()) }
            }
            unsafe fn __project(&self, index: #size, field: #size) -> *const #void {
                unsafe extern "C" {
                    #[link_name = #project]
                    fn project(this: *const #void, index: #size, field: #size) -> *const #void;
                }
                unsafe { project(::cxx::core::ptr::from_ref(self).cast(), index, field) }
            }
        }
    }
}

fn expand_lookup(key: &NamedImplKey, conditional: &ConditionalImpl, types: &Types) -> TokenStream {
    let ty = key.outer;
    let cfg = conditional.cfg.into_attr();
    let marker = native_lookup_marker(key, types);
    let lookup = format!("{}$lookup", key.symbol);
    let void = quote!(::cxx::core::ffi::c_void);
    quote! {
        #cfg unsafe impl ::cxx::private::Lookup<#marker> for #ty {
            unsafe fn __lookup(&self, key: *const #void) -> ::cxx::core::result::Result<*const #void, ::cxx::Exception> {
                unsafe extern "C" {
                    #[link_name = #lookup]
                    fn lookup(this: *const #void, key: *const #void, result: *mut *const #void) -> ::cxx::private::Result;
                }
                let mut result = ::cxx::core::ptr::null();
                unsafe { lookup(::cxx::core::ptr::from_ref(self).cast(), key, &mut result).exception()?; }
                ::cxx::core::result::Result::Ok(result)
            }
        }
    }
}

fn expand_pointer_read(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
    tag: TokenStream,
) -> TokenStream {
    let cfg = conditional.cfg.into_attr();
    let kind = key.outer.native_constructor().unwrap().pointer_kind();
    let (generics, inner) = generics::split_for_impl(key, conditional, types);
    let read = format!("{}$read", key.symbol);
    let (result, abi, cast) = if matches!(key.outer, Type::WeakPtr(_)) {
        (
            quote!(::cxx::core::primitive::bool),
            quote!(::cxx::core::primitive::bool),
            None,
        )
    } else {
        (
            quote!(*const Self),
            quote!(*const ::cxx::core::ffi::c_void),
            Some(quote!(.cast())),
        )
    };
    quote_spanned! {key.end_span=>
        #cfg
        #[automatically_derived]
        unsafe impl #generics ::cxx::memory::PointerRead<::cxx::memory::#kind, #tag> for #inner {
            type Output = #result;
            unsafe fn __read(ptr: *const ::cxx::core::ffi::c_void) -> Self::Output {
                unsafe extern "C" {
                    #[link_name = #read]
                    fn read(ptr: *const ::cxx::core::ffi::c_void) -> #abi;
                }
                unsafe { read(ptr) #cast }
            }
        }
    }
}

fn expand_vector_reserve(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    let cfg = conditional.cfg.into_attr();
    let tag = operation_marker(key, conditional, types);
    let (generics, inner) = generics::split_for_impl(key, conditional, types);
    let reserve = format!("{}$try_reserve", mangle::vector_read(&key.symbol));
    quote_spanned! {key.end_span=>
        #cfg
        #[automatically_derived]
        unsafe impl #generics ::cxx::private::VectorReserve<#tag> for #inner {
            unsafe fn __try_reserve(v: ::cxx::core::pin::Pin<&mut ::cxx::CxxVector<Self>>, total: ::cxx::core::primitive::usize) -> ::cxx::core::primitive::bool {
                unsafe extern "C" {
                    #[link_name = #reserve]
                    fn reserve(v: *mut ::cxx::core::ffi::c_void, total: ::cxx::core::primitive::usize) -> ::cxx::core::primitive::bool;
                }
                unsafe { reserve(::cxx::core::ptr::from_mut(::cxx::core::pin::Pin::get_unchecked_mut(v)).cast(), total) }
            }
        }
    }
}

fn expand_vector_read(
    key: &NamedImplKey,
    conditional: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    let cfg = conditional.cfg.into_attr();
    let exclude_full = if let Some(full) = types.impls.primary.get(&ImplKey::CxxVector(key.clone()))
    {
        if full.cfg.into_attr().is_none() {
            return TokenStream::new();
        }
        let full_cfg = full.cfg.as_meta();
        Some(quote!(#[cfg(not(#full_cfg))]))
    } else {
        None
    };
    let tag = operation_marker(key, conditional, types);
    let (generics, inner) = generics::split_for_impl(key, conditional, types);
    let prefix = mangle::vector_read(&key.symbol);
    let size = format!("{prefix}$size");
    let capacity = format!("{prefix}$capacity");
    let at = format!("{prefix}$at");
    quote_spanned! {key.end_span=>
        #cfg
        #exclude_full
        #[automatically_derived]
        unsafe impl #generics ::cxx::private::VectorRead<#tag> for #inner {
            fn __read_size(v: &::cxx::CxxVector<Self>) -> ::cxx::core::primitive::usize {
                unsafe extern "C" {
                    #[link_name = #size]
                    fn size(v: *const ::cxx::core::ffi::c_void) -> ::cxx::core::primitive::usize;
                }
                unsafe { size(::cxx::core::ptr::from_ref(v).cast()) }
            }
            fn __read_capacity(v: &::cxx::CxxVector<Self>) -> ::cxx::core::primitive::usize {
                unsafe extern "C" {
                    #[link_name = #capacity]
                    fn capacity(v: *const ::cxx::core::ffi::c_void) -> ::cxx::core::primitive::usize;
                }
                unsafe { capacity(::cxx::core::ptr::from_ref(v).cast()) }
            }
            unsafe fn __read_at(v: *mut ::cxx::CxxVector<Self>, pos: ::cxx::core::primitive::usize) -> *mut Self {
                unsafe extern "C" {
                    #[link_name = #at]
                    fn at(v: *const ::cxx::core::ffi::c_void, pos: ::cxx::core::primitive::usize) -> *const ::cxx::core::ffi::c_void;
                }
                unsafe { at(v.cast(), pos).cast_mut().cast() }
            }
        }
    }
}

fn expand_cxx_optional(
    key: &NamedImplKey,
    conditional_impl: &ConditionalImpl,
    types: &Types,
) -> TokenStream {
    let prefix = format!("{}$", mangle::optional(&key.symbol));
    let marker = key.inner.is_native_container().then(|| {
        let tag = operation_marker(key, conditional_impl, types);
        quote!(<#tag>)
    });
    let link_has_value = format!("{}has_value", prefix);
    let link_get = format!("{}get", prefix);

    let name = generics::concise_rust_name(key.inner);
    let (impl_generics, inner_with_generics) =
        generics::split_for_impl(key, conditional_impl, types);

    let cfg = conditional_impl.cfg.into_attr();
    let begin_span = conditional_impl
        .explicit_impl
        .map_or(key.begin_span, |explicit| explicit.impl_token.span);
    let end_span = conditional_impl
        .explicit_impl
        .map_or(key.end_span, |explicit| explicit.brace_token.span.join());
    let unsafe_token = format_ident!("unsafe", span = begin_span);

    quote_spanned! {end_span=>
        #cfg
        #[automatically_derived]
        #unsafe_token impl #impl_generics ::cxx::optional::OptionalElement #marker for #inner_with_generics {
            fn __typename(f: &mut ::cxx::core::fmt::Formatter<'_>) -> ::cxx::core::fmt::Result {
                f.write_str(#name)
            }
            fn __has_value(opt: &::cxx::CxxOptional<Self>) -> ::cxx::core::primitive::bool {
                unsafe extern "C" {
                    #[link_name = #link_has_value]
                    fn __has_value #impl_generics(
                        opt: &::cxx::CxxOptional<#inner_with_generics>,
                    ) -> ::cxx::core::primitive::bool;
                }
                unsafe { __has_value(opt) }
            }
            unsafe fn __get(opt: &::cxx::CxxOptional<Self>) -> *const Self {
                unsafe extern "C" {
                    #[link_name = #link_get]
                    fn __get #impl_generics(
                        opt: &::cxx::CxxOptional<#inner_with_generics>,
                    ) -> *const ::cxx::core::ffi::c_void;
                }
                unsafe { __get(opt).cast::<Self>() }
            }
        }
    }
}

fn expand_return_type(ret: &Option<Type>) -> TokenStream {
    match ret {
        Some(ret) => quote!(-> #ret),
        None => TokenStream::new(),
    }
}

fn indirect_return(sig: &Signature, types: &Types, lang: Lang) -> bool {
    sig.ret.as_ref().is_some_and(|ret| {
        sig.throws
            || types.needs_indirect_abi(ret)
            || match lang {
                Lang::Cxx | Lang::CxxUnwind => types.contains_elided_lifetime(ret),
                Lang::Rust => false,
            }
    })
}

// Conversion is recursive only for values with a distinct bridge layout.
// Handles inside a value retain their existing in-place representation.
fn value_repr(ty: &Type) -> TokenStream {
    match ty {
        Type::Apply(a) if a.kind == Kind::Result => {
            let ok = value_repr(&a.args[0]);
            let err = value_repr(&a.args[1]);
            quote!(::cxx::private::RustResult<#ok, #err>)
        }
        Type::Apply(a) if matches!(a.kind, Kind::Arc | Kind::Weak) => {
            let weak = a.kind == Kind::Weak;
            let inner = &a.args[0];
            quote!(::cxx::private::RustArc<#inner, #weak>)
        }
        Type::Void(_) => quote!(::cxx::core::primitive::u8),
        Type::Apply(a) if a.kind == Kind::Option => {
            let inner = value_repr(&a.args[0]);
            quote!(::cxx::private::RustOption<#inner>)
        }
        Type::RustVec(t) => {
            let elem = &t.inner;
            quote!(::cxx::private::RustVec<#elem>)
        }
        Type::RustBox(_) => quote!(*mut ::cxx::core::ffi::c_void),
        ty if ty == RustString => quote!(::cxx::private::RustString),
        _ => quote!(#ty),
    }
}

fn encode_value(ty: &Type, expr: TokenStream) -> TokenStream {
    match ty {
        Type::Apply(a) if a.kind == Kind::Result => {
            let ok = encode_value(&a.args[0], quote!(__value));
            let err = encode_value(&a.args[1], quote!(__error));
            quote!(::cxx::private::RustResult::from_result((#expr).map(|__value| #ok).map_err(|__error| #err)))
        }
        Type::Apply(a) if a.kind == Kind::Arc => quote!(::cxx::private::RustArc::from_arc(#expr)),
        Type::Apply(a) if a.kind == Kind::Weak => quote!(::cxx::private::RustArc::from_weak(#expr)),
        Type::Void(_) => quote!({ let () = #expr; 0u8 }),
        Type::Apply(a) if a.kind == Kind::Option => {
            let inner = encode_value(&a.args[0], quote!(__value));
            quote!(::cxx::private::RustOption::from_option((#expr).map(|__value| #inner)))
        }
        Type::RustBox(_) => {
            quote!(::cxx::alloc::boxed::Box::into_raw(#expr).cast::<::cxx::core::ffi::c_void>())
        }
        Type::RustVec(_) => quote!(::cxx::private::RustVec::from(#expr)),
        ty if ty == RustString => quote!(::cxx::private::RustString::from(#expr)),
        _ => expr,
    }
}

fn decode_value(ty: &Type, expr: TokenStream) -> TokenStream {
    match ty {
        Type::Apply(a) if a.kind == Kind::Result => {
            let ok = decode_value(&a.args[0], quote!(__value));
            let err = decode_value(&a.args[1], quote!(__error));
            quote!((#expr).into_result().map(|__value| #ok).map_err(|__error| #err))
        }
        Type::Apply(a) if a.kind == Kind::Arc => quote!((#expr).into_arc()),
        Type::Apply(a) if a.kind == Kind::Weak => quote!((#expr).into_weak()),
        Type::Void(_) => quote!({ let _ = #expr; }),
        Type::Apply(a) if a.kind == Kind::Option => {
            let inner = decode_value(&a.args[0], quote!(__value));
            quote!((#expr).into_option().map(|__value| #inner))
        }
        Type::RustBox(_) => quote!(::cxx::alloc::boxed::Box::from_raw((#expr).cast())),
        Type::RustVec(_) => quote!((#expr).into_vec()),
        ty if ty == RustString => quote!((#expr).into_string()),
        _ => expr,
    }
}

fn native_from_ptr(r: &crate::syntax::NativeRef, ptr: TokenStream) -> TokenStream {
    let name = &r.name;
    let capability = quote!(::cxx::#name::from_raw((#ptr).cast()));
    if r.optional {
        capability
    } else {
        quote!(#capability.expect("null native reference"))
    }
}

fn native_to_ptr(r: &crate::syntax::NativeRef, value: TokenStream) -> TokenStream {
    if !r.optional {
        return quote!(#value.as_ptr().cast());
    }
    let null = if r.mutable() {
        quote!(::cxx::core::ptr::null_mut())
    } else {
        quote!(::cxx::core::ptr::null())
    };
    quote!(#value.map_or(#null, |handle| handle.as_ptr().cast()))
}

fn expand_extern_type(ty: &Type, types: &Types, proper: bool) -> TokenStream {
    match ty {
        Type::NativeRef(r) if r.mutable() => quote!(*mut ::cxx::core::ffi::c_void),
        Type::NativeRef(_) => quote!(*const ::cxx::core::ffi::c_void),
        Type::Span(s) => {
            if s.mutable {
                quote!(::cxx::private::SpanRepr<*mut ::cxx::core::ffi::c_void>)
            } else {
                quote!(::cxx::private::SpanRepr<*const ::cxx::core::ffi::c_void>)
            }
        }
        Type::Apply(_) => value_repr(ty),
        ty if ty.string_view().is_some() => quote!(::cxx::private::ViewRepr),
        Type::Ident(ident) if ident.rust == RustString => {
            let span = ident.rust.span();
            quote_spanned!(span=> ::cxx::private::RustString)
        }
        Type::RustBox(ty) | Type::UniquePtr(ty) => {
            let span = ty.name.span();
            if proper && types.is_considered_improper_ctype(&ty.inner) {
                quote_spanned!(span=> *mut ::cxx::core::ffi::c_void)
            } else {
                let inner = expand_extern_type(&ty.inner, types, proper);
                quote_spanned!(span=> *mut #inner)
            }
        }
        Type::RustVec(ty) => {
            // Replace Vec<Foo> with ::cxx::private::RustVec<Foo>. Both have the
            // same layout but only the latter has a predictable ABI. Note that
            // the overall size and alignment are independent of the element
            // type, but the field order inside of Vec may not be.
            let span = ty.name.span();
            let langle = ty.langle;
            let elem = &ty.inner;
            let rangle = ty.rangle;
            quote_spanned!(span=> ::cxx::private::RustVec #langle #elem #rangle)
        }
        Type::Ref(ty) => {
            let ampersand = ty.ampersand;
            let lifetime = &ty.lifetime;
            let mutability = ty.mutability;
            match &ty.inner {
                Type::Ident(ident) if ident.rust == RustString => {
                    let span = ident.rust.span();
                    quote_spanned!(span=> #ampersand #lifetime #mutability ::cxx::private::RustString)
                }
                Type::RustVec(ty) => {
                    let span = ty.name.span();
                    let langle = ty.langle;
                    let inner = &ty.inner;
                    let rangle = ty.rangle;
                    quote_spanned!(span=> #ampersand #lifetime #mutability ::cxx::private::RustVec #langle #inner #rangle)
                }
                inner if proper && types.is_considered_improper_ctype(inner) => {
                    let star = Token![*](ampersand.span);
                    match ty.mutable {
                        false => quote!(#star const ::cxx::core::ffi::c_void),
                        true => quote!(#star #mutability ::cxx::core::ffi::c_void),
                    }
                }
                _ => quote!(#ty),
            }
        }
        Type::Ptr(ty) => {
            if proper && types.is_considered_improper_ctype(&ty.inner) {
                let star = ty.star;
                let mutability = &ty.mutability;
                quote!(#star #mutability ::cxx::core::ffi::c_void)
            } else {
                quote!(#ty)
            }
        }
        Type::Str(ty) => {
            let span = ty.ampersand.span;
            let rust_str = Ident::new("RustStr", syn::spanned::Spanned::span(&ty.inner));
            quote_spanned!(span=> ::cxx::private::#rust_str)
        }
        Type::SliceRef(ty) => {
            let span = ty.ampersand.span;
            let rust_slice = Ident::new("RustSlice", ty.bracket.span.join());
            quote_spanned!(span=> ::cxx::private::#rust_slice)
        }
        _ => quote!(#ty),
    }
}

fn expand_extern_return_type(
    sig: &Signature,
    types: &Types,
    proper: bool,
    lang: Lang,
) -> TokenStream {
    let ret = match &sig.ret {
        Some(ret) if !indirect_return(sig, types, lang) => ret,
        _ => return TokenStream::new(),
    };
    let ty = expand_extern_type(ret, types, proper);
    quote!(-> #ty)
}

pub(crate) fn display_namespaced(name: &Pair) -> impl Display + '_ {
    struct Namespaced<'a>(&'a Pair);

    impl<'a> Display for Namespaced<'a> {
        fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            for segment in &self.0.namespace {
                write!(formatter, "{segment}::")?;
            }
            write!(formatter, "{}", self.0.cxx)
        }
    }

    Namespaced(name)
}
