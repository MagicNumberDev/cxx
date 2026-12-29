mod borrow;

use self::borrow::Borrows;
use crate::syntax::application::{Argument, Constructor};
use crate::syntax::atom::Atom::{self, *};
use crate::syntax::atom::CharKind;
use crate::syntax::message::Message;
use crate::syntax::native::{Codec, CodecArg};
use crate::syntax::native_type::NativeType;
use crate::syntax::report::Errors;
use crate::syntax::set::UnorderedSet;
use crate::syntax::template::{TemplateArg, TemplateInstance};
use crate::syntax::visit::{self, Visit};
use crate::syntax::{
    Api, Array, Enum, ExternFn, ExternType, FnKind, Impl, Lang, Lifetimes, NamedType, NativeReturn,
    Ptr, Receiver, Ref, Signature, SliceRef, Struct, Trait, Ty1, Type, TypeAlias, Types, error,
    ident, trivial,
};
use proc_macro2::{Delimiter, Group, Ident, TokenStream};
use quote::{ToTokens, quote};
use std::fmt::Display;
use syn::{GenericParam, Generics, Lifetime};

pub(crate) struct Check<'a> {
    apis: &'a [Api],
    types: &'a Types<'a>,
    errors: &'a mut Errors,
    generator: Generator,
}

pub(crate) enum Generator {
    // cxx-build crate, cxxbridge cli, cxx-gen.
    #[cfg_attr(proc_macro, expect(dead_code))]
    Build,
    // cxxbridge-macro. This is relevant in that the macro output is going to
    // get fed straight to rustc, so for errors that rustc already contains
    // logic to catch (probably with a better diagnostic than what the proc
    // macro API is able to produce), we avoid duplicating them in our own
    // diagnostics.
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    Macro,
}

pub(crate) fn typecheck(cx: &mut Errors, apis: &[Api], types: &Types, generator: Generator) {
    do_typecheck(&mut Check {
        apis,
        types,
        errors: cx,
        generator,
    });
}

fn do_typecheck(cx: &mut Check) {
    ident::check_all(cx, cx.apis);
    for codec in cx.types.codecs.keys() {
        check_codec(cx, codec);
    }

    for ty in cx.types {
        // A view's ABI carrier only exists at a call boundary. Forming a
        // pointer into a native object would require matching its STL layout.
        let inner = match ty {
            Type::Ref(t) => Some(&t.inner),
            Type::Ptr(t) => Some(&t.inner),
            Type::Span(t) | Type::SliceRef(t) => Some(&t.inner),
            Type::Array(t) => Some(&t.inner),
            Type::RustBox(t) | Type::RustVec(t) => Some(&t.inner),
            _ => ty.native_constructor().map(|t| &t.inner),
        };
        if inner.is_some_and(|t| matches!(t, Type::NativeRef(_))) {
            cx.error(
                ty,
                "native references require a call boundary and cannot be stored as elements",
            );
            continue;
        }
        if inner.is_some_and(|t| matches!(t, Type::Span(_))) {
            cx.error(ty, "CxxSpan requires a by-value bridge boundary");
            continue;
        }
        if inner.is_some_and(Type::rust_container) && !matches!(ty, Type::Ref(r) if !r.mutable) {
            cx.error(ty, "Rust containers require a shared borrow");
            continue;
        }
        if inner.is_some_and(|t| matches!(t, Type::Apply(a) if a.kind.value())) {
            cx.error(ty, "Rust value carriers require a by-value bridge boundary");
            continue;
        }
        if inner.is_some_and(|t| t.string_view().is_some()) {
            cx.error(
                ty,
                "a native string view requires a by-value bridge boundary",
            );
            continue;
        }
        if let Some(t) = ty.native_constructor() {
            check_native_identity(cx, t);
            // Flat upstream handles retain their lifetime parameters in the
            // Rust impl. Recursive native operations have a closed identity.
            if (t.inner.is_native_container() || matches!(ty, Type::CxxOptional(_)))
                && !closed_target(cx.types, &t.inner)
            {
                cx.error(
                    t,
                    "native template arguments cannot erase a borrowed lifetime",
                );
            }
        }
        match ty {
            Type::Apply(a) => {
                if cx.types.resolutions.contains_key(&a.name) {
                    cx.error(ty, format!("{} conflicts with a declared type", a.name));
                }
                match NativeType::ordered(a, &cx.types.type_names()) {
                    Some(Ok(node)) if cx.types.instances.contains(&node) => cx.error(
                        ty,
                        "named and built-in spelling of the same native type; use one spelling",
                    ),
                    Some(Err(message)) => cx.error(ty, message),
                    _ => {}
                }
                for arg in &a.args {
                    match a.kind.argument() {
                        Argument::NativeObject => {
                            if !is_native_object(cx.types, arg) || !closed_target(cx.types, arg) {
                                cx.error(arg, "expected an addressable C++ object without a borrowed lifetime");
                            }
                        }
                        Argument::RustObject => {
                            let rust_object = is_rust_object(cx.types, arg)
                                || cx.types.arc_target_alias(ty).is_some();
                            if !rust_object || !closed_target(cx.types, arg) {
                                cx.error(arg, "expected a Rust object without a borrowed lifetime");
                            }
                        }
                        Argument::OwnedValue { allow_unit } => {
                            if !is_owned_value(cx.types, arg, allow_unit) {
                                cx.error(
                                    arg,
                                    format!(
                                        "unsupported {} payload; expected an owned bridge value",
                                        a.name
                                    ),
                                );
                            } else if !matches!(arg, Type::Apply(_))
                                && !closed_target(cx.types, arg)
                            {
                                cx.error(
                                    arg,
                                    "owned bridge values cannot erase a borrowed lifetime",
                                );
                            }
                        }
                    }
                }
            }
            Type::Ident(ident) => check_type_ident(cx, ident),
            Type::RustBox(ptr) => check_type_box(cx, ptr),
            Type::RustVec(ty) => check_type_rust_vec(cx, ty),
            Type::UniquePtr(ptr) => check_pointer_target(cx, ptr, "unique_ptr"),
            Type::SharedPtr(ptr) => check_pointer_target(cx, ptr, "shared_ptr"),
            Type::WeakPtr(ptr) => check_pointer_target(cx, ptr, "weak_ptr"),
            Type::CxxVector(ptr) => check_type_cxx_vector(cx, ptr),
            Type::NativeRef(r) => {
                if r.optional
                    && cx
                        .types
                        .resolutions
                        .contains_key(&proc_macro2::Ident::new("Option", r.name.span()))
                {
                    cx.error(ty, "Option conflicts with a declared type");
                }
                if cx.types.resolutions.contains_key(&r.name) {
                    cx.error(ty, format!("{} conflicts with a declared type", r.name));
                }
                if !matches!(&r.inner, Type::Ident(i) if !cx.types.rust.contains(&i.rust)
                    && !matches!(Atom::from(&i.rust),Some(RustString|StringView(_))))
                    && !r.inner.is_native_container()
                {
                    cx.error(ty, "native reference requires a C++ object type");
                }
            }
            Type::Ref(ty) => check_type_ref(cx, ty),
            Type::Ptr(ty) => check_type_ptr(cx, ty),
            Type::Array(array) => check_type_array(cx, array),
            Type::Fn(ty) => check_type_fn(cx, ty),
            Type::Span(s) => {
                if matches!(&s.inner, Type::Ident(i) if !cx.types.rust.contains(&i.rust) && i.rust != RustString)
                {
                    check_type_slice_ref(cx, s);
                } else {
                    cx.error(
                        ty,
                        "CxxSpan requires a contiguous element with a shared layout",
                    );
                }
            }
            Type::SliceRef(ty) => check_type_slice_ref(cx, ty),
            Type::CxxOptional(ty) => check_type_cxx_optional(cx, ty),
            Type::Str(_) | Type::Void(_) => {}
        }
    }

    for api in cx.apis {
        match api {
            Api::Include(_) => {}
            Api::Struct(strct) => check_api_struct(cx, strct),
            Api::Enum(enm) => check_api_enum(cx, enm),
            Api::CxxType(ety) | Api::RustType(ety) => {
                check_api_type(cx, ety);
                if let Some(instance) = &ety.instance {
                    check_instance_lifetimes(cx, instance, &ety.name.rust, &ety.generics);
                }
            }
            Api::CxxFunction(efn) | Api::RustFunction(efn) => check_api_fn(cx, efn),
            Api::TypeAlias(alias) => {
                check_api_type_alias(cx, alias);
                if let Some(instance) = &alias.instance {
                    check_instance_lifetimes(cx, instance, &alias.name.rust, &alias.generics);
                }
            }
            Api::Impl(imp) => check_api_impl(cx, imp),
        }
    }
}

impl Check<'_> {
    pub(crate) fn error(&mut self, sp: impl ToTokens, msg: impl Display) {
        self.errors.error(sp, msg);
    }
}

fn check_type_ident(cx: &mut Check, name: &NamedType) {
    let ident = &name.rust;
    if let Some(atom @ CxxString(_)) = Atom::from(ident)
        && cx.types.instances.contains(&NativeType::atom(atom))
    {
        cx.error(name, format!("{ident} and a named std::basic_string instance refer to the same native type; use one spelling"));
    }
    if matches!(Atom::from(ident), Some(StringView(_))) && name.generics.lifetimes.len() != 1 {
        cx.error(name, "a native string view requires one lifetime parameter");
        return;
    }
    if check_not_template(cx, ident) {
        return;
    }
    if Atom::from(ident).is_none()
        && !cx.types.structs.contains_key(ident)
        && !cx.types.enums.contains_key(ident)
        && !cx.types.cxx.contains(ident)
        && !cx.types.rust.contains(ident)
    {
        let msg = format!("unsupported type: {}", ident);
        cx.error(ident, msg);
    }
}

// Reports that a template was used where a type is required. Returns whether
// an error was reported.
fn check_not_template(cx: &mut Check, ident: &Ident) -> bool {
    if cx.types.templates.contains_key(ident) {
        let msg = format!(
            "`{0}` is a template rather than a type; name an instance of it with #[cxx_instance({0}<...>)]",
            ident,
        );
        cx.error(ident, msg);
        true
    } else {
        false
    }
}

fn check_type_box(cx: &mut Check, ptr: &Ty1) {
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.cxx.contains(&ident.rust)
            && !cx.types.aliases.contains_key(&ident.rust)
            && !cx.types.structs.contains_key(&ident.rust)
            && !cx.types.enums.contains_key(&ident.rust)
        {
            cx.error(ptr, error::BOX_CXX_TYPE.msg);
        }

        if Atom::from(&ident.rust).is_none() {
            return;
        }
    }

    cx.error(ptr, "unsupported target type of Box");
}

fn check_type_rust_vec(cx: &mut Check, ty: &Ty1) {
    match &ty.inner {
        Type::Ident(ident) => {
            if cx.types.cxx.contains(&ident.rust)
                && !cx.types.aliases.contains_key(&ident.rust)
                && !cx.types.structs.contains_key(&ident.rust)
                && !cx.types.enums.contains_key(&ident.rust)
            {
                cx.error(ty, "Rust Vec containing C++ type is not supported yet");
                return;
            }

            match Atom::from(&ident.rust) {
                None
                | Some(
                    Bool | Char(_) | U8 | U16 | U32 | U64 | Usize | I8 | I16 | I32 | I64 | Isize
                    | F32 | F64 | RustString,
                ) => return,
                Some(CxxString(_) | StringView(_)) => {}
            }
        }
        Type::Str(_) => return,
        Type::RustBox(ty1) => {
            check_type_box(cx, ty1);
            return;
        }
        _ => {}
    }

    cx.error(ty, "unsupported element type of Vec");
}

fn check_pointer_target(cx: &mut Check, ptr: &Ty1, kind: &str) {
    if ptr.inner.is_native_container() {
        return;
    }
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.rust.contains(&ident.rust) {
            cx.error(ptr, format!("{kind} of a Rust type is not supported yet"));
            return;
        }
        match Atom::from(&ident.rust) {
            None | Some(CxxString(_)) => return,
            Some(Char(CharKind::Narrow) | RustString) => {}
            Some(_)
                if kind != "unique_ptr" || ptr.pointer == crate::syntax::PointerMode::Borrowed =>
            {
                return;
            }
            _ => {}
        }
    }
    cx.error(ptr, format!("unsupported {kind} target type"));
}

fn check_type_cxx_vector(cx: &mut Check, ptr: &Ty1) {
    check_native_element(cx, ptr, "vector");
}

fn check_type_cxx_optional(cx: &mut Check, ptr: &Ty1) {
    if cx.types.try_resolve(&ptr.name).is_some() {
        cx.error(
            ptr,
            "CxxOptional<T> conflicts with a declared type named CxxOptional",
        );
    } else {
        check_native_element(cx, ptr, "optional");
    }
}

// Each constructor is visited separately. Never enumerate its possible
// parents. Only addressable native objects can be projected as Rust borrows.
fn check_native_element(cx: &mut Check, ptr: &Ty1, kind: &str) {
    if ptr.inner.is_native_container() {
        return;
    }
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.rust.contains(&ident.rust) {
            cx.error(
                ptr,
                format!("C++ {kind} containing a Rust type is not supported yet"),
            );
            return;
        }
        match Atom::from(&ident.rust) {
            Some(Bool) if kind == "vector" => {
                cx.error(
                    ptr,
                    "std::vector<bool> uses proxy references and cannot provide &bool",
                );
                return;
            }
            Some(Bool | Char(CharKind::Narrow) | RustString) => {}
            _ => return,
        }
    }
    cx.error(ptr, format!("unsupported {kind} element type"));
}

// An opaque named instance and a built-in specialization cannot both
// define the Rust representation of one native object in the same bridge.
fn check_native_identity(cx: &mut Check, t: &Ty1) {
    match NativeType::application(t, &cx.types.type_names()) {
        Some(Ok(node)) if cx.types.instances.contains(&node) => {
            let name = node.name.join("::");
            cx.error(t, format!("{}<T> and a named #[cxx_instance({name}<T>)] refer to the same native type; use one spelling", t.name));
        }
        Some(Err(msg)) => cx.error(t, msg),
        _ => {}
    }
}

// An alias can carry a lifetime on the right-hand side even if the name
// itself has no parameters. Inspect nested generic arguments as well.
fn alias_has_lifetime(types: &Types, name: &Ident) -> bool {
    fn contains_lifetime(ty: &syn::Type) -> bool {
        match ty {
            syn::Type::Reference(_) => true,
            syn::Type::Path(path) => path.path.segments.iter().any(|segment| {
                let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
                    return false;
                };
                args.args.iter().any(|arg| match arg {
                    syn::GenericArgument::Lifetime(_) => true,
                    syn::GenericArgument::Type(ty) => contains_lifetime(ty),
                    _ => false,
                })
            }),
            syn::Type::Tuple(tuple) => tuple.elems.iter().any(contains_lifetime),
            syn::Type::Array(array) => contains_lifetime(&array.elem),
            _ => false,
        }
    }
    types
        .aliases
        .get(name)
        .is_some_and(|alias| contains_lifetime(&alias.ty))
}

fn check_instance_lifetimes(
    cx: &mut Check,
    instance: &TemplateInstance,
    name: &Ident,
    generics: &Lifetimes,
) {
    if !generics.lifetimes.is_empty() || alias_has_lifetime(cx.types, name) {
        cx.error(
            name,
            "a named template instance cannot erase a borrowed lifetime",
        );
    }
    for arg in &instance.args {
        check_template_arg(
            cx,
            arg,
            "template arguments cannot erase a borrowed lifetime through an alias",
        );
    }
}

// Check source names before C++ spelling erases the distinction between a
// local alias, a named specialization and an inline specialization. Each
// named instance is checked at its declaration, including indirect aliases.
fn check_template_arg(cx: &mut Check, arg: &TemplateArg, message: &str) {
    match arg {
        TemplateArg::Named(id) => {
            if alias_has_lifetime(cx.types, id) || Borrows::in_template_argument(cx.types, id) {
                cx.error(id, message);
            }
        }
        TemplateArg::Instance(instance) => {
            for child in &instance.args {
                check_template_arg(cx, child, message);
            }
        }
        TemplateArg::Extent(_) => {}
    }
}

// A specialization has no lifetime in its linkage identity. Reject lifetimes
// even if hidden under one or more intervening constructors or aliases.
fn closed_target(types: &Types, ty: &Type) -> bool {
    match ty {
        Type::Ident(i) => {
            i.generics.lifetimes.is_empty()
                && !alias_has_lifetime(types, &i.rust)
                && types
                    .try_resolve(i)
                    .is_none_or(|r| r.generics.lifetimes.is_empty())
        }
        Type::Apply(a) => a.args.iter().all(|arg| closed_target(types, arg)),
        Type::RustBox(t) | Type::RustVec(t) => closed_target(types, &t.inner),
        // These shapes are already rejected by the containing type's
        // legality check. Do not report them again as lifetime erasure.
        Type::NativeRef(_)
        | Type::Ref(_)
        | Type::Ptr(_)
        | Type::Str(_)
        | Type::Span(_)
        | Type::SliceRef(_)
        | Type::Array(_)
        | Type::Fn(_)
        | Type::Void(_) => true,
        _ => ty
            .native_constructor()
            .is_some_and(|t| closed_target(types, &t.inner)),
    }
}

fn is_native_object(types: &Types, ty: &Type) -> bool {
    match ty {
        Type::Ident(i) => {
            !types.rust.contains(&i.rust)
                && !matches!(Atom::from(&i.rust), Some(RustString | StringView(_)))
        }
        _ => ty.is_native_container(),
    }
}

fn is_rust_object(types: &Types, ty: &Type) -> bool {
    match ty {
        Type::Ident(i) => {
            !matches!(Atom::from(&i.rust), Some(CxxString(_) | StringView(_)))
                && (!types.cxx.contains(&i.rust)
                    || types.structs.contains_key(&i.rust)
                    || types.enums.contains_key(&i.rust))
        }
        _ => ty.rust_container(),
    }
}

// A by-value payload needs an owned ABI representation. Handles transfer
// ownership independently of whether their target has a shared layout.
fn is_owned_value(types: &Types, ty: &Type, allow_unit: bool) -> bool {
    match ty {
        Type::Void(_) => allow_unit,
        Type::Ident(i) => {
            (ty.is_atom() || types.enums.contains_key(&i.rust))
                && !is_unsized(types, ty)
                && ty.string_view().is_none()
        }
        _ => ty.constructor().is_some_and(Constructor::owns_value),
    }
}

fn check_type_ref(cx: &mut Check, ty: &Ref) {
    if ty.mutable
        && !ty.pinned
        && let Some(requires_pin) = match &ty.inner {
            Type::Ident(ident)
                if matches!(Atom::from(&ident.rust), Some(CxxString(_)))
                    || (cx.types.cxx.contains(&ident.rust)
                        && !cx.types.structs.contains_key(&ident.rust)
                        && !cx.types.enums.contains_key(&ident.rust)
                        && !cx.types.aliases.contains_key(&ident.rust)) =>
            {
                Some(ident.rust.to_string())
            }
            Type::Apply(a) if a.kind.native() => Some(format!("{}<...>", a.name)),
            Type::CxxVector(_) => Some("CxxVector<...>".to_owned()),
            Type::CxxOptional(_) => Some("CxxOptional<...>".to_owned()),
            _ => None,
        }
    {
        cx.error(
            ty,
            format!(
                "mutable reference to C++ type requires a pin -- use Pin<&mut {}>",
                requires_pin,
            ),
        );
    }

    match ty.inner {
        Type::Fn(_) | Type::Void(_) => {}
        Type::Ref(_) => {
            cx.error(ty, "C++ does not allow references to references");
            return;
        }
        _ => return,
    }

    cx.error(ty, "unsupported reference type");
}

fn check_type_ptr(cx: &mut Check, ty: &Ptr) {
    match ty.inner {
        Type::Fn(_) | Type::Void(_) => {}
        Type::Ref(_) => {
            cx.error(ty, "C++ does not allow pointer to reference as a type");
            return;
        }
        _ => return,
    }

    cx.error(ty, "unsupported pointer type");
}

fn check_type_slice_ref(cx: &mut Check, ty: &SliceRef) {
    let supported = !is_unsized(cx.types, &ty.inner)
        || match &ty.inner {
            Type::Ident(ident) => {
                cx.types.rust.contains(&ident.rust) || cx.types.aliases.contains_key(&ident.rust)
            }
            _ => false,
        };

    if !supported {
        let mutable = if ty.mutable { "mut " } else { "" };
        let mut msg = format!("unsupported &{}[T] element type", mutable);
        if let Type::Ident(ident) = &ty.inner
            && cx.types.cxx.contains(&ident.rust)
            && !cx.types.structs.contains_key(&ident.rust)
            && !cx.types.enums.contains_key(&ident.rust)
        {
            msg += ": opaque C++ type is not supported yet";
        }
        cx.error(ty, msg);
    }
}

fn check_type_array(cx: &mut Check, ty: &Array) {
    let supported = !is_unsized(cx.types, &ty.inner);

    if !supported {
        cx.error(ty, "unsupported array element type");
    }
}

fn check_type_fn(cx: &mut Check, ty: &Signature) {
    let result = ty
        .ret
        .as_ref()
        .map(|ret| Borrows::of(cx.types, ret))
        .unwrap_or_default();
    if result.native {
        cx.error(ty, "a scoped callback cannot return a native reference");
    } else if result.any()
        && ty
            .args
            .iter()
            .any(|arg| Borrows::of(cx.types, &arg.ty).native)
    {
        cx.error(
            ty,
            "a scoped native callback cannot return a borrow or view",
        );
    }
    for arg in &ty.args {
        if let Type::NativeRef(r) = &arg.ty
            && r.lifetime.ident != "_"
        {
            cx.error(
                arg,
                "callback native references require a fresh elided lifetime",
            );
        }
    }
    if ty.throws {
        cx.error(ty, "function pointer returning Result is not supported yet");
    }

    for arg in &ty.args {
        if let Type::Ptr(_) = arg.ty
            && ty.unsafety.is_none()
        {
            cx.error(
                arg,
                "pointer argument requires that the function pointer be marked unsafe",
            );
        }
    }
}

// An ordinary extern declaration can specify that a shared type is already
// defined in a header. An instance instead changes the C++ spelling of every
// use, while Rust would still use the shared layout. Check after collection so
// neither declaration order nor an instance alias can bypass this restriction.
fn check_shared_name(cx: &mut Check, name: &Ident) {
    check_reserved_name(cx, name);
    if cx.types.instance_index.contains_key(name) {
        cx.error(
            name,
            "a shared type cannot also name a C++ template instance",
        );
    }
}

fn check_api_struct(cx: &mut Check, strct: &Struct) {
    let name = &strct.name;
    check_shared_name(cx, &name.rust);
    check_lifetimes(cx, &strct.generics);

    if strct.fields.is_empty() {
        let span = span_for_struct_error(strct);
        cx.error(span, "structs without any fields are not supported");
    }

    if cx.types.cxx.contains(&name.rust)
        && let Some(ety) = cx.types.untrusted.get(&name.rust)
    {
        let msg = "extern shared struct must be declared in an `unsafe extern` block";
        cx.error(ety, msg);
    }

    for derive in &strct.derives {
        match derive.what {
            Trait::Clone
            | Trait::Copy
            | Trait::Debug
            | Trait::Default
            | Trait::Eq
            | Trait::Hash
            | Trait::Ord
            | Trait::PartialEq
            | Trait::PartialOrd
            | Trait::Serialize
            | Trait::Deserialize => {}
            Trait::BitAnd | Trait::BitOr | Trait::BitXor => {
                let msg = format!(
                    "derive({}) is currently only supported on enums, not structs",
                    derive,
                );
                cx.error(derive, msg);
            }
            Trait::ExternType => {
                let msg = format!("derive({}) on shared struct is not supported", derive);
                cx.error(derive, msg);
            }
        }
    }

    for field in &strct.fields {
        if matches!(field.ty, Type::NativeRef(_)) {
            cx.error(
                field,
                "native references cannot be fields of shared structs",
            );
        } else if matches!(field.ty, Type::Span(_)) {
            cx.error(field, "CxxSpan cannot be a field of a shared struct");
        } else if matches!(field.ty, Type::Apply(_)) {
            cx.error(
                field,
                "Rust value carriers cannot be fields of shared structs",
            );
        } else if field.ty.string_view().is_some() {
            cx.error(
                field,
                "native string views cannot be fields of shared structs",
            );
        } else if let Type::Fn(_) = field.ty {
            cx.error(
                field,
                "function pointers in a struct field are not implemented yet",
            );
        } else if is_unsized(cx.types, &field.ty) {
            let desc = describe(cx.types, &field.ty);
            let msg = format!("using {} by value is not supported", desc);
            cx.error(field, msg);
        }
    }
}

fn check_api_enum(cx: &mut Check, enm: &Enum) {
    check_shared_name(cx, &enm.name.rust);
    check_lifetimes(cx, &enm.generics);

    if enm.variants.is_empty() && !enm.explicit_repr {
        let span = span_for_enum_error(enm);
        cx.error(
            span,
            "explicit #[repr(...)] is required for enum without any variants",
        );
    }

    for derive in &enm.derives {
        match derive.what {
            Trait::BitAnd
            | Trait::BitOr
            | Trait::BitXor
            | Trait::Clone
            | Trait::Copy
            | Trait::Debug
            | Trait::Eq
            | Trait::Hash
            | Trait::Ord
            | Trait::PartialEq
            | Trait::PartialOrd
            | Trait::Serialize
            | Trait::Deserialize => {}
            Trait::Default => {
                let default_variants = enm.variants.iter().filter(|v| v.default).count();
                if default_variants != 1 {
                    let mut msg = Message::new();
                    write!(
                        msg,
                        "derive(Default) on enum requires exactly one variant to be marked with #[default]"
                    );
                    if default_variants > 0 {
                        write!(msg, " (found {})", default_variants);
                    }
                    cx.error(derive, msg);
                }
            }
            Trait::ExternType => {
                let msg = "derive(ExternType) on shared enum is not supported";
                cx.error(derive, msg);
            }
        }
    }
}

fn check_api_type(cx: &mut Check, ety: &ExternType) {
    check_reserved_name(cx, &ety.name.rust);
    check_lifetimes(cx, &ety.generics);

    for derive in &ety.derives {
        if derive.what == Trait::ExternType && ety.lang == Lang::Rust {
            continue;
        }
        let lang = match ety.lang {
            Lang::Rust => "Rust",
            Lang::Cxx | Lang::CxxUnwind => "C++",
        };
        let msg = format!(
            "derive({}) on opaque {} type is not supported yet",
            derive, lang,
        );
        cx.error(derive, msg);
    }

    if !ety.bounds.is_empty() {
        let bounds = &ety.bounds;
        let span = quote!(#(#bounds)*);
        cx.error(span, "extern type bounds are not implemented yet");
    }

    if let Some(reasons) = cx.types.required_trivial.get(&ety.name.rust) {
        let msg = format!(
            "needs a cxx::ExternType impl in order to be used as {}",
            trivial::as_what(&ety.name, reasons),
        );
        cx.error(ety, msg);
    }
}

fn check_api_fn(cx: &mut Check, efn: &ExternFn) {
    match efn.lang {
        Lang::Cxx | Lang::CxxUnwind => {
            if !efn.generics.params.is_empty() && !efn.trusted {
                let ref span = span_for_generics_error(efn);
                cx.error(span, "extern C++ function with lifetimes must be declared in `unsafe extern \"C++\"` block");
            }
        }
        Lang::Rust => {
            if !efn.generics.params.is_empty() && efn.unsafety.is_none() {
                let ref span = span_for_generics_error(efn);
                let message = format!(
                    "must be `unsafe fn {}` in order to expose explicit lifetimes to C++",
                    efn.name.rust,
                );
                cx.error(span, message);
            }
        }
    }

    check_generics(cx, &efn.generics);
    check_native_references(cx, efn);

    match &efn.kind {
        FnKind::Method(receiver) => {
            let ref span = span_for_receiver_error(receiver);

            if receiver.native.is_some()
                && (efn.lang == Lang::Rust
                    || !cx.types.cxx.contains(&receiver.ty.rust)
                    || cx.types.structs.contains_key(&receiver.ty.rust))
            {
                cx.error(
                    span,
                    "a native member receiver requires an opaque extern C++ class",
                );
            } else if receiver.ty.rust == "Self" {
                let mutability = match receiver.mutable {
                    true => "mut ",
                    false => "",
                };
                let msg = format!(
                    "unnamed receiver type is only allowed if the surrounding extern block contains exactly one extern type; use `self: &{mutability}TheType`",
                    mutability = mutability,
                );
                cx.error(span, msg);
            } else if check_not_template(cx, &receiver.ty.rust) {
                // Reported by check_not_template.
            } else if receiver.native.is_none()
                && cx.types.instance_index.contains_key(&receiver.ty.rust)
            {
                cx.error(
                    span,
                    "member functions on a template instance are not supported yet; use a free function that takes the instance as an argument",
                );
            } else if cx.types.enums.contains_key(&receiver.ty.rust) {
                cx.error(
                    span,
                    "unsupported receiver type; C++ does not allow member functions on enums",
                );
            } else if !cx.types.structs.contains_key(&receiver.ty.rust)
                && !cx.types.cxx.contains(&receiver.ty.rust)
                && !cx.types.rust.contains(&receiver.ty.rust)
            {
                cx.error(span, "unrecognized receiver type");
            } else if receiver.native.is_none()
                && receiver.mutable
                && !receiver.pinned
                && cx.types.cxx.contains(&receiver.ty.rust)
                && !cx.types.structs.contains_key(&receiver.ty.rust)
                && !cx.types.aliases.contains_key(&receiver.ty.rust)
            {
                cx.error(
                    span,
                    format!(
                        "mutable reference to opaque C++ type requires a pin -- use `self: Pin<&mut {}>`",
                        receiver.ty.rust,
                    ),
                );
            }
        }
        FnKind::Assoc(self_type) => {
            if check_not_template(cx, self_type) {
                // Reported by check_not_template.
            } else if cx.types.instance_index.contains_key(self_type) {
                cx.error(
                    self_type,
                    "associated functions on a template instance are not supported yet; use a free function that returns the instance",
                );
            } else if cx.types.enums.contains_key(self_type) {
                cx.error(
                    self_type,
                    "unsupported self type; C++ does not allow member functions on enums",
                );
            } else if !cx.types.structs.contains_key(self_type)
                && !cx.types.cxx.contains(self_type)
                && !cx.types.rust.contains(self_type)
            {
                cx.error(self_type, "unrecognized self type");
            }
        }
        FnKind::Free => {}
    }

    for arg in &efn.args {
        if let Type::Fn(_) = arg.ty {
            if efn.lang == Lang::Rust {
                cx.error(
                    arg,
                    "passing a function pointer from C++ to Rust is not implemented yet",
                );
            }
        } else if let Type::Ptr(_) = arg.ty {
            if efn.unsafety.is_none() {
                cx.error(
                    arg,
                    "pointer argument requires that the function be marked unsafe",
                );
            }
        } else if is_unsized(cx.types, &arg.ty) {
            let desc = describe(cx.types, &arg.ty);
            let msg = format!("passing {} by value is not supported", desc);
            cx.error(arg, msg);
        }
    }

    if let Some(ty) = &efn.ret {
        if ty.string_view().is_some() || matches!(ty, Type::Span(_)) {
            check_view_return(cx, efn, ty);
        }
        if let Type::Fn(_) = ty {
            cx.error(ty, "returning a function pointer is not implemented yet");
        } else if is_unsized(cx.types, ty) {
            let desc = describe(cx.types, ty);
            let msg = format!("returning {} by value is not supported", desc);
            cx.error(ty, msg);
        }
    }

    if let Some(native_return) = &efn.sig.native_return {
        check_native_return(cx, efn, native_return);
    }
    check_native_args(cx, efn);

    if efn.lang == Lang::Cxx {
        check_mut_return_restriction(cx, efn);
    }
}

// Builtins and shared layouts expose ordinary Rust views. An arbitrary
// native write on these targets needs an explicit alias/invalidation check.
fn opaque_target(types: &Types, ty: &Type) -> bool {
    matches!(ty, Type::Ident(i) if types.cxx.contains(&i.rust)
        && !types.structs.contains_key(&i.rust) && !types.enums.contains_key(&i.rust))
}

fn check_native_references(cx: &mut Check, efn: &ExternFn) {
    let receiver = efn.receiver();
    let mut has_native_input = receiver.is_some_and(|r| r.native.is_some());
    for arg in &efn.args {
        has_native_input = has_native_input || Borrows::of(cx.types, &arg.ty).native;
        let Type::NativeRef(r) = &arg.ty else {
            continue;
        };
        if efn.lang == Lang::Rust && r.lifetime.ident == "static" {
            cx.error(arg, "native reference input from C++ cannot be 'static");
        }
        if efn.lang != Lang::Rust
            && efn.unsafety.is_none()
            && r.mutable()
            && !opaque_target(cx.types, &r.inner)
        {
            cx.error(arg,"native write access to this target requires unsafe fn to exclude conflicting borrows and invalidation");
        }
    }
    let Some(ret) = &efn.ret else { return };
    let Type::NativeRef(r) = ret else {
        if has_native_input && efn.unsafety.is_none() && Borrows::of(cx.types, ret).any() {
            cx.error(
                ret,
                "native access cannot justify a safe Rust borrow or view return",
            );
        }
        return;
    };
    // Native receivers are normalized by the parser. An ordinary Rust
    // receiver can still supply a named lifetime for an elided return. Use
    // it when looking for conflicting inputs, not just when selecting self.
    let output = if r.lifetime.ident == "_" {
        receiver
            .and_then(|s| s.lifetime.as_ref())
            .unwrap_or(&r.lifetime)
    } else {
        &r.lifetime
    };
    let elided = output.ident == "_";
    let same = |lt: Option<&Lifetime>| elided || lt == Some(output);
    // A const method may expose independently writable storage, but neither
    // its name nor the result type proves this. Require an explicit unsafe
    // contract even for distinct opaque classes. Never upgrade the receiver.
    let projection = |s: &Receiver| {
        if efn.unsafety.is_none() || efn.lang == Lang::Rust || !opaque_target(cx.types, &r.inner) {
            return false;
        }
        let owner = Type::Ident(NamedType::new(s.ty.rust.clone()));
        let names = cx.types.type_names();
        opaque_target(cx.types, &owner)
            && NativeType::resolve(&owner, &names)
                .zip(NativeType::resolve(&r.inner, &names))
                .is_some_and(|(owner, target)| owner != target)
    };
    let mut sources = 0;
    let mut permitted = true;
    if let Some(s) = receiver
        && same(s.lifetime.as_ref())
    {
        sources += 1;
        permitted = !r.mutable() || s.mutable || projection(s);
    }
    // Elided method outputs always come from self. For an explicit lifetime,
    // checking just one compatible argument would let a second, read-only
    // source acquire write permission by sharing its lifetime.
    if !elided || receiver.is_none() {
        for arg in &efn.args {
            // An outer handle or reference can have a different lifetime
            // from the borrows stored in its target. Neither kind of wrapper
            // upgrades those inner borrows to writable sources.
            let (source, inner) = match &arg.ty {
                Type::NativeRef(r) => (Some((Some(&r.lifetime), r.mutable())), &r.inner),
                Type::Ref(r) => (Some((r.lifetime.as_ref(), r.mutable)), &r.inner),
                ty => (None, ty),
            };
            if r.mutable() && Borrows::of(cx.types, inner).overlaps(output) {
                permitted = false;
            }
            if let Some((lt, write)) = source
                && same(lt)
            {
                sources += 1;
                permitted &= !r.mutable() || write;
            }
        }
    }
    let valid = permitted && sources != 0 && (!elided || sources == 1);
    if !valid || output.ident == "static" && efn.unsafety.is_none() {
        cx.error(
            ret,
            "native reference return needs a matching input lifetime and access permission",
        );
    }
}

// An unconstrained return lifetime could be chosen as 'static by a caller.
// Trust the foreign implementation to uphold the declared borrow, but require
// an explicit static contract or an input borrow it can be tied to.
fn check_view_return(cx: &mut Check, efn: &ExternFn, ty: &Type) {
    let (lifetime, mutable, kind) = match ty {
        Type::Span(s) => (s.lifetime.as_ref(), s.mutable, "CxxSpan"),
        Type::Ident(view) => (view.generics.lifetimes.first(), false, "string view"),
        _ => return,
    };
    // Method lifetime elision chooses the receiver even if another
    // parameter happens to be mutable.
    if mutable
        && lifetime.is_none_or(|lt| lt.ident == "_")
        && efn
            .receiver()
            .is_some_and(|r| r.native.is_some() || !r.mutable)
    {
        cx.error(
            ty,
            "CxxSpan return lifetime must be tied to an exclusive input borrow",
        );
        return;
    }
    let accepts = |source: Option<&Lifetime>, exclusive: bool| {
        (!mutable || exclusive) && lifetime.is_none_or(|lt| lt.ident == "_" || source == Some(lt))
    };
    if (lifetime.is_some_and(|lt| lt.ident == "static") && (!mutable || efn.unsafety.is_some()))
        || efn
            .receiver()
            .is_some_and(|r| r.native.is_none() && accepts(r.lifetime.as_ref(), r.mutable))
        || efn.args.iter().any(|arg| match &arg.ty {
            Type::Ref(r) | Type::Str(r) => accepts(r.lifetime.as_ref(), r.mutable),
            Type::Span(s) | Type::SliceRef(s) => accepts(s.lifetime.as_ref(), s.mutable),
            Type::Ident(id) if arg.ty.string_view().is_some() => {
                accepts(id.generics.lifetimes.first(), false)
            }
            _ => false,
        })
    {
        return;
    }
    let source = if mutable {
        "an exclusive input borrow"
    } else {
        "an input borrow or explicitly 'static"
    };
    cx.error(
        ty,
        format!("{kind} return lifetime must be tied to {source}"),
    );
}

fn check_codec(cx: &mut Check, codec: &Codec) {
    for arg in &codec.args {
        match arg {
            CodecArg::Codec(child) => check_codec(cx, child),
            CodecArg::Native(arg) => check_template_arg(
                cx,
                arg,
                "codec template arguments cannot erase a borrowed lifetime",
            ),
        }
    }
}

fn check_native_type(cx: &mut Check, ty: &NamedType, what: &str) {
    if check_not_template(cx, &ty.rust) {
        // Reported by check_not_template.
    } else if Atom::from(&ty.rust).is_none()
        && !cx.types.structs.contains_key(&ty.rust)
        && !cx.types.enums.contains_key(&ty.rust)
        && !cx.types.cxx.contains(&ty.rust)
        && !cx.types.rust.contains(&ty.rust)
    {
        cx.error(
            ty,
            format!("unrecognized native {} type: {}", what, ty.rust),
        );
    }
}

fn check_native_return(cx: &mut Check, efn: &ExternFn, native_return: &NativeReturn) {
    let span: TokenStream = match &native_return.native {
        Some(native) => native.to_token_stream(),
        None => native_return.codec.ident().to_token_stream(),
    };
    if efn.lang != Lang::Cxx {
        cx.error(
            &span,
            "#[cxx_return] is only supported on functions declared in an extern \"C++\" block",
        );
    }
    if !efn.throws {
        cx.error(
            &span,
            "#[cxx_return] requires the function to return Result<...>",
        );
    }
    let is_owning = matches!(
        &efn.ret,
        Some(Type::SharedPtr(_) | Type::UniquePtr(_) | Type::RustBox(_) | Type::RustVec(_))
    );
    let owned_repr = efn
        .ret
        .as_ref()
        .is_some_and(|ty| !Borrows::of(cx.types, ty).any());
    if !owned_repr || (!is_owning && native_return.native.is_some()) {
        match &efn.ret {
            Some(ty) => {
                let desc = describe(cx.types, ty);
                let msg = if native_return.native.is_none() {
                    format!(
                        "#[cxx_return] requires an owning or by-value return type such as SharedPtr or UniquePtr, not {}",
                        desc,
                    )
                } else {
                    format!(
                        "#[cxx_return] requires an owning return type such as SharedPtr or UniquePtr, not {}",
                        desc,
                    )
                };
                cx.error(ty, msg);
            }
            None => cx.error(
                &span,
                "#[cxx_return] requires the function to return a value inside Result<...>",
            ),
        }
    }
    if let Some(native) = &native_return.native {
        check_native_type(cx, native, "return");
    }
}

fn check_native_args(cx: &mut Check, efn: &ExternFn) {
    if efn.sig.native_args.is_empty() {
        return;
    }
    // The shim destroys scoped argument storage before Rust gets the result,
    // even without a return codec. No other input can extend that storage.
    if efn.native_return.is_none()
        && efn
            .native_args
            .iter()
            .any(crate::syntax::NativeArg::is_scoped_codec)
        && let Some(ret) = &efn.ret
        && Borrows::of(cx.types, ret).any()
    {
        cx.error(
            ret,
            "a scoped codec cannot return a borrow, view or native reference",
        );
    }
    let mut seen = UnorderedSet::new();
    for native_arg in &efn.sig.native_args {
        let span: TokenStream = match &native_arg.native {
            Some(native) => native.to_token_stream(),
            None => native_arg.name.to_token_stream(),
        };
        if efn.lang != Lang::Cxx {
            cx.error(
                &span,
                "#[cxx_arg] is only supported on functions declared in an extern \"C++\" block",
            );
        }
        if !efn.throws {
            cx.error(
                &span,
                "#[cxx_arg] requires the function to return Result<...>",
            );
        }
        if !seen.insert(&native_arg.name) {
            cx.error(
                &native_arg.name,
                format!("duplicate #[cxx_arg] for argument `{}`", native_arg.name),
            );
            continue;
        }
        let Some(arg) = efn.args.iter().find(|arg| arg.name.rust == native_arg.name) else {
            cx.error(
                &native_arg.name,
                format!("no argument named `{}`", native_arg.name),
            );
            continue;
        };
        let borrowed = Borrows::of(cx.types, &arg.ty).any();
        if let Some(native) = &native_arg.native {
            match &arg.ty {
                Type::SharedPtr(_) | Type::UniquePtr(_) | Type::RustBox(_) | Type::RustVec(_)
                    if !borrowed => {}
                ty => {
                    let desc = describe(cx.types, ty);
                    cx.error(
                        ty,
                        format!(
                            "#[cxx_arg] requires an owning argument type such as SharedPtr or UniquePtr, not {}",
                            desc,
                        ),
                    );
                }
            }
            check_native_type(cx, native, "argument");
        } else if borrowed {
            let desc = describe(cx.types, &arg.ty);
            cx.error(
                &arg.ty,
                format!(
                    "#[cxx_arg] requires an owning or by-value argument type such as SharedPtr or UniquePtr, not {}",
                    desc,
                ),
            );
        }
    }
}

fn check_api_type_alias(cx: &mut Check, alias: &TypeAlias) {
    if matches!(
        Atom::from(&alias.name.rust),
        Some(StringView(_) | CxxString(_) | Char(_))
    ) {
        check_reserved_name(cx, &alias.name.rust);
    }
    check_lifetimes(cx, &alias.generics);

    for derive in &alias.derives {
        let msg = format!("derive({}) on extern type alias is not supported", derive);
        cx.error(derive, msg);
    }
}

fn check_api_impl(cx: &mut Check, imp: &Impl) {
    let ty = &imp.ty;
    let uses_builtin_owner =
        ty.uses_builtin_owner_abi(|id| cx.types.instance_index.contains_key(id));

    check_lifetimes(cx, &imp.impl_generics);
    if imp.reserve
        && (imp.reuse.is_some()
            || !matches!(
                ty.impl_key(&cx.types.type_names()),
                Some(crate::syntax::instantiate::ImplKey::VectorRead(_))
            ))
    {
        cx.error(
            imp,
            "#[cxx_reserve] requires a locally defined vector of native compositions",
        );
        return;
    }

    if let Some(negative) = imp.negative_token {
        let span = quote!(#negative #ty);
        cx.error(span, "negative impl is not supported yet");
        return;
    }

    match ty {
        Type::UniquePtr(_) if uses_builtin_owner => {
            cx.error(
                imp,
                "this pointer target already has a built-in implementation",
            );
        }
        Type::RustBox(ty)
        | Type::RustVec(ty)
        | Type::UniquePtr(ty)
        | Type::SharedPtr(ty)
        | Type::WeakPtr(ty)
        | Type::CxxVector(ty)
        | Type::CxxOptional(ty) => {
            if let Type::Ident(inner) = &ty.inner {
                // Reject `impl Vec<u8>` and other built-in impls.
                if Atom::from(&inner.rust).is_some() {
                    cx.error(imp, "unsupported Self type of explicit impl");
                }
            }
        }
        Type::Apply(a) if a.kind.native() || a.kind.rust_container() => {}
        // Reject `impl fn() -> &S {}`, `impl [S]`, etc.
        _ => cx.error(imp, "unsupported Self type of explicit impl"),
    }
}

fn check_mut_return_restriction(cx: &mut Check, efn: &ExternFn) {
    if efn.unsafety.is_some() {
        // Unrestricted as long as the function is made unsafe-to-call.
        return;
    }

    match &efn.ret {
        Some(Type::Ref(ty)) if ty.mutable => {}
        Some(Type::Span(slice) | Type::SliceRef(slice)) if slice.mutable => {}
        _ => return,
    }

    if let Some(receiver) = efn.receiver() {
        if receiver.native.is_none() && receiver.mutable {
            return;
        }
        let Some(resolve) = cx.types.try_resolve(&receiver.ty) else {
            return;
        };
        if !resolve.generics.lifetimes.is_empty() {
            return;
        }
    }

    struct FindLifetimeMut<'a> {
        cx: &'a Check<'a>,
        found: bool,
    }

    impl<'t, 'a> Visit<'t> for FindLifetimeMut<'a> {
        fn visit_type(&mut self, ty: &'t Type) {
            self.found |= match ty {
                Type::Ref(ty) => ty.mutable,
                Type::Span(slice) | Type::SliceRef(slice) => slice.mutable,
                Type::Ident(ident) if Atom::from(&ident.rust).is_none() => {
                    match self.cx.types.try_resolve(ident) {
                        Some(resolve) => !resolve.generics.lifetimes.is_empty(),
                        None => true,
                    }
                }
                _ => false,
            };
            visit::visit_type(self, ty);
        }
    }

    let mut visitor = FindLifetimeMut { cx, found: false };

    for arg in &efn.args {
        visitor.visit_type(&arg.ty);
    }

    if visitor.found {
        return;
    }

    cx.error(
        efn,
        "&mut return type is not allowed unless there is a &mut argument",
    );
}

fn check_reserved_name(cx: &mut Check, ident: &Ident) {
    if ident == "Box"
        || ident == "UniquePtr"
        || ident == "SharedPtr"
        || ident == "WeakPtr"
        || ident == "Vec"
        || ident == "CxxVector"
        || ident == "CxxSpan"
        || ident == "CxxBasicString"
        || ident == "CxxBasicStringView"
        || ident == "str"
        || Atom::from(ident).is_some()
    {
        cx.error(ident, "reserved name");
    }
}

fn check_reserved_lifetime(cx: &mut Check, lifetime: &Lifetime) {
    if lifetime.ident == "static" {
        match cx.generator {
            Generator::Macro => { /* rustc already reports this */ }
            Generator::Build => {
                cx.error(lifetime, error::RESERVED_LIFETIME);
            }
        }
    }
}

fn check_lifetimes(cx: &mut Check, generics: &Lifetimes) {
    for lifetime in &generics.lifetimes {
        check_reserved_lifetime(cx, lifetime);
    }
}

fn check_generics(cx: &mut Check, generics: &Generics) {
    for generic_param in &generics.params {
        if let GenericParam::Lifetime(def) = generic_param {
            check_reserved_lifetime(cx, &def.lifetime);
        }
    }
}

fn is_unsized(types: &Types, ty: &Type) -> bool {
    match ty {
        Type::Ident(ident) => {
            let ident = &ident.rust;
            matches!(Atom::from(ident), Some(CxxString(_)))
                || (types.cxx.contains(ident)
                    && !types.structs.contains_key(ident)
                    && !types.enums.contains_key(ident)
                    && !(types.aliases.contains_key(ident)
                        && types.required_trivial.contains_key(ident)))
                || types.rust.contains(ident)
        }
        Type::Apply(a) => a.kind.native() || a.kind.rust_container(),
        Type::NativeRef(_) => false,
        Type::Array(array) => is_unsized(types, &array.inner),
        Type::CxxVector(_) | Type::CxxOptional(_) | Type::Fn(_) | Type::Void(_) => true,
        Type::RustBox(_)
        | Type::RustVec(_)
        | Type::UniquePtr(_)
        | Type::SharedPtr(_)
        | Type::WeakPtr(_)
        | Type::Ref(_)
        | Type::Ptr(_)
        | Type::Str(_)
        | Type::Span(_)
        | Type::SliceRef(_) => false,
    }
}

fn span_for_struct_error(strct: &Struct) -> TokenStream {
    let struct_token = strct.struct_token;
    let mut brace_token = Group::new(Delimiter::Brace, TokenStream::new());
    brace_token.set_span(strct.brace_token.span.join());
    quote!(#struct_token #brace_token)
}

fn span_for_enum_error(enm: &Enum) -> TokenStream {
    let enum_token = enm.enum_token;
    let mut brace_token = Group::new(Delimiter::Brace, TokenStream::new());
    brace_token.set_span(enm.brace_token.span.join());
    quote!(#enum_token #brace_token)
}

fn span_for_receiver_error(receiver: &Receiver) -> TokenStream {
    let ampersand = receiver.ampersand;
    let lifetime = &receiver.lifetime;
    let mutability = receiver.mutability;
    if let Some(native) = &receiver.native {
        let ty = &receiver.ty;
        quote!(#native<#lifetime,#ty>)
    } else if receiver.shorthand {
        let var = receiver.var;
        quote!(#ampersand #lifetime #mutability #var)
    } else {
        let ty = &receiver.ty;
        quote!(#ampersand #lifetime #mutability #ty)
    }
}

fn span_for_generics_error(efn: &ExternFn) -> TokenStream {
    let unsafety = efn.unsafety;
    let fn_token = efn.fn_token;
    let generics = &efn.generics;
    quote!(#unsafety #fn_token #generics)
}

fn describe(types: &Types, ty: &Type) -> String {
    match ty {
        Type::Ident(ident) => {
            if types.structs.contains_key(&ident.rust) {
                "struct".to_owned()
            } else if types.enums.contains_key(&ident.rust) {
                "enum".to_owned()
            } else if types.aliases.contains_key(&ident.rust) {
                "C++ type".to_owned()
            } else if types.cxx.contains(&ident.rust) {
                "opaque C++ type".to_owned()
            } else if types.rust.contains(&ident.rust) {
                "opaque Rust type".to_owned()
            } else if matches!(Atom::from(&ident.rust), Some(CxxString(_))) {
                "C++ string".to_owned()
            } else if Atom::from(&ident.rust) == Some(Char(CharKind::Narrow)) {
                "C char".to_owned()
            } else {
                ident.rust.to_string()
            }
        }
        Type::NativeRef(r) => r.name.to_string(),
        Type::Apply(a) => a.name.to_string(),
        Type::RustBox(_) => "Box".to_owned(),
        Type::RustVec(_) => "Vec".to_owned(),
        Type::UniquePtr(_) => "unique_ptr".to_owned(),
        Type::SharedPtr(_) => "shared_ptr".to_owned(),
        Type::WeakPtr(_) => "weak_ptr".to_owned(),
        Type::Ref(_) => "reference".to_owned(),
        Type::Ptr(_) => "raw pointer".to_owned(),
        Type::Str(_) => "&str".to_owned(),
        Type::CxxVector(_) => "C++ vector".to_owned(),
        Type::CxxOptional(_) => "C++ optional".to_owned(),
        Type::Span(_) => "CxxSpan".to_owned(),
        Type::SliceRef(_) => "slice".to_owned(),
        Type::Fn(_) => "function pointer".to_owned(),
        Type::Void(_) => "()".to_owned(),
        Type::Array(_) => "array".to_owned(),
    }
}
