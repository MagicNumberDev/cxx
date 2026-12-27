use crate::syntax::atom::Atom::{self, *};
use crate::syntax::message::Message;
use crate::syntax::report::Errors;
use crate::syntax::set::UnorderedSet;
use crate::syntax::template::InstanceArg;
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

    for ty in cx.types {
        match ty {
            Type::Ident(ident) => check_type_ident(cx, ident),
            Type::RustBox(ptr) => check_type_box(cx, ptr),
            Type::RustVec(ty) => check_type_rust_vec(cx, ty),
            Type::UniquePtr(ptr) => check_type_unique_ptr(cx, ptr),
            Type::SharedPtr(ptr) => check_type_shared_ptr(cx, ptr),
            Type::WeakPtr(ptr) => check_type_weak_ptr(cx, ptr),
            Type::CxxVector(ptr) => check_type_cxx_vector(cx, ptr),
            Type::Ref(ty) => check_type_ref(cx, ty),
            Type::Ptr(ty) => check_type_ptr(cx, ty),
            Type::Array(array) => check_type_array(cx, array),
            Type::Fn(ty) => check_type_fn(cx, ty),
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
            Api::CxxType(ety) | Api::RustType(ety) => check_api_type(cx, ety),
            Api::CxxFunction(efn) | Api::RustFunction(efn) => check_api_fn(cx, efn),
            Api::TypeAlias(alias) => check_api_type_alias(cx, alias),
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

// Whether a smart pointer or container type may hold the given named type.
fn check_instance_container(cx: &mut Check, ptr: &Ty1, what: &str) -> bool {
    if let Type::Ident(ident) = &ptr.inner
        && cx.types.instance_index.contains_key(&ident.rust)
    {
        let msg = format!("{} of a template instance is not supported yet", what);
        cx.error(ptr, msg);
        return false;
    }
    true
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
                    Bool | Char | U8 | U16 | U32 | U64 | Usize | I8 | I16 | I32 | I64 | Isize | F32
                    | F64 | RustString,
                ) => return,
                Some(CxxString) => {}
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

fn check_type_unique_ptr(cx: &mut Check, ptr: &Ty1) {
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.rust.contains(&ident.rust) {
            cx.error(ptr, "unique_ptr of a Rust type is not supported yet");
            return;
        }

        match Atom::from(&ident.rust) {
            None | Some(CxxString) => return,
            _ => {}
        }
    } else if matches!(&ptr.inner, Type::CxxVector(_) | Type::CxxOptional(_)) {
        return;
    }

    cx.error(ptr, "unsupported unique_ptr target type");
}

fn check_type_shared_ptr(cx: &mut Check, ptr: &Ty1) {
    if !check_instance_container(cx, ptr, "shared_ptr") {
        return;
    }
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.rust.contains(&ident.rust) {
            cx.error(ptr, "shared_ptr of a Rust type is not supported yet");
            return;
        }

        match Atom::from(&ident.rust) {
            None
            | Some(
                Bool | U8 | U16 | U32 | U64 | Usize | I8 | I16 | I32 | I64 | Isize | F32 | F64
                | CxxString,
            ) => return,
            Some(Char | RustString) => {}
        }
    } else if let Type::CxxVector(_) = &ptr.inner {
        cx.error(ptr, "std::shared_ptr<std::vector> is not supported yet");
        return;
    }

    cx.error(ptr, "unsupported shared_ptr target type");
}

fn check_type_weak_ptr(cx: &mut Check, ptr: &Ty1) {
    if !check_instance_container(cx, ptr, "weak_ptr") {
        return;
    }
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.rust.contains(&ident.rust) {
            cx.error(ptr, "weak_ptr of a Rust type is not supported yet");
            return;
        }

        match Atom::from(&ident.rust) {
            None
            | Some(
                Bool | U8 | U16 | U32 | U64 | Usize | I8 | I16 | I32 | I64 | Isize | F32 | F64
                | CxxString,
            ) => return,
            Some(Char | RustString) => {}
        }
    } else if let Type::CxxVector(_) = &ptr.inner {
        cx.error(ptr, "std::weak_ptr<std::vector> is not supported yet");
        return;
    }

    cx.error(ptr, "unsupported weak_ptr target type");
}

fn check_type_cxx_vector(cx: &mut Check, ptr: &Ty1) {
    if !check_instance_container(cx, ptr, "C++ vector") {
        return;
    }
    if let Type::Ident(ident) = &ptr.inner {
        if cx.types.rust.contains(&ident.rust) {
            cx.error(
                ptr,
                "C++ vector containing a Rust type is not supported yet",
            );
            return;
        }

        match Atom::from(&ident.rust) {
            None
            | Some(
                U8 | U16 | U32 | U64 | Usize | I8 | I16 | I32 | I64 | Isize | F32 | F64 | CxxString,
            ) => return,
            Some(Char) => { /* todo */ }
            Some(Bool | RustString) => {}
        }
    }

    cx.error(ptr, "unsupported vector element type");
}

fn check_type_cxx_optional(cx: &mut Check, ptr: &Ty1) {
    // Preserve pre-extension bridges with an opaque type named CxxOptional.
    // Only a bridge using the new generic syntax needs an unambiguous name.
    if cx.types.try_resolve(&ptr.name).is_some() {
        cx.error(
            ptr,
            "CxxOptional<T> conflicts with a declared type named CxxOptional",
        );
        return;
    }
    let Type::Ident(ident) = &ptr.inner else {
        cx.error(ptr, "unsupported optional element type");
        return;
    };
    if cx.types.rust.contains(&ident.rust) {
        cx.error(
            ptr,
            "C++ optional containing a Rust type is not supported yet",
        );
        return;
    }
    if cx.types.templates.contains_key(&ident.rust) {
        // check_type_ident reports that the element is a template.
        return;
    }
    match Atom::from(&ident.rust) {
        None => {
            if !cx.types.structs.contains_key(&ident.rust)
                && !cx.types.enums.contains_key(&ident.rust)
                && !cx.types.cxx.contains(&ident.rust)
                && !cx.types.aliases.contains_key(&ident.rust)
            {
                cx.error(ptr, "unsupported optional element type");
                return;
            }
            check_optional_mixing(cx, ptr, &ident.rust);
        }
        Some(
            U8 | U16 | U32 | U64 | Usize | I8 | I16 | I32 | I64 | Isize | F32 | F64 | CxxString,
        ) => {}
        Some(Bool | Char | RustString) => {
            cx.error(ptr, "unsupported optional element type");
        }
    }
}

// A named `#[cxx_instance(optional<T>)]` and `CxxOptional<T>` denote the
// same native std::optional<T>. Using both would emit two unrelated Rust
// types with ambiguous ownership operations, so reject the mix explicitly.
fn check_optional_mixing(cx: &mut Check, span: &Ty1, element: &Ident) {
    let element_symbol = if let Some(&index) = cx.types.instance_index.get(element) {
        cx.types.instances[index].symbol.clone()
    } else if let Some(resolution) = cx.types.try_resolve(element) {
        resolution.name.to_symbol()
    } else {
        return;
    };
    for instance in &cx.types.instances {
        if instance.template.namespace.iter().count() == 1
            && instance
                .template
                .namespace
                .iter()
                .next()
                .is_some_and(|ns| ns == "std")
            && instance.template.cxx == *"optional"
            && instance.args.len() == 1
        {
            let arg_symbol = match &instance.args[0] {
                InstanceArg::Type(pair) => pair.to_symbol(),
                InstanceArg::Instance(index) => cx.types.instances[*index].symbol.clone(),
            };
            if arg_symbol == element_symbol {
                cx.error(
                    span,
                    "CxxOptional<T> and a named #[cxx_instance(std::optional<T>)] refer to the same native type; use one spelling",
                );
                return;
            }
        }
    }
}

fn check_type_ref(cx: &mut Check, ty: &Ref) {
    if ty.mutable
        && !ty.pinned
        && let Some(requires_pin) = match &ty.inner {
            Type::Ident(ident)
                if ident.rust == CxxString
                    || (cx.types.cxx.contains(&ident.rust)
                        && !cx.types.structs.contains_key(&ident.rust)
                        && !cx.types.enums.contains_key(&ident.rust)
                        && !cx.types.aliases.contains_key(&ident.rust)) =>
            {
                Some(ident.rust.to_string())
            }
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
        if let Type::Fn(_) = field.ty {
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

    match &efn.kind {
        FnKind::Method(receiver) => {
            let ref span = span_for_receiver_error(receiver);

            if receiver.ty.rust == "Self" {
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
            } else if cx.types.instance_index.contains_key(&receiver.ty.rust) {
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
            } else if receiver.mutable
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
        None => native_return.codec.rust.to_token_stream(),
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
    let allow_value =
        native_return.native.is_none() && matches!(&efn.ret, Some(ty) if !is_borrowed_type(ty));
    if !is_owning && !allow_value {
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

fn is_borrowed_type(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Ref(_) | Type::Ptr(_) | Type::Str(_) | Type::SliceRef(_) | Type::Fn(_)
    )
}

fn check_native_args(cx: &mut Check, efn: &ExternFn) {
    if efn.sig.native_args.is_empty() {
        return;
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
        if let Some(native) = &native_arg.native {
            match &arg.ty {
                Type::SharedPtr(_) | Type::UniquePtr(_) | Type::RustBox(_) | Type::RustVec(_) => {}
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
        } else if is_borrowed_type(&arg.ty) {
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
    check_lifetimes(cx, &alias.generics);

    for derive in &alias.derives {
        let msg = format!("derive({}) on extern type alias is not supported", derive);
        cx.error(derive, msg);
    }
}

fn check_api_impl(cx: &mut Check, imp: &Impl) {
    let ty = &imp.ty;

    check_lifetimes(cx, &imp.impl_generics);

    if let Some(negative) = imp.negative_token {
        let span = quote!(#negative #ty);
        cx.error(span, "negative impl is not supported yet");
        return;
    }

    match ty {
        Type::UniquePtr(ty) if matches!(&ty.inner, Type::CxxOptional(_)) => {
            if let Type::CxxOptional(opt) = &ty.inner
                && let Type::Ident(inner) = &opt.inner
                && Atom::from(&inner.rust).is_some()
            {
                cx.error(imp, "unsupported Self type of explicit impl");
            }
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
        Some(Type::SliceRef(slice)) if slice.mutable => {}
        _ => return,
    }

    if let Some(receiver) = efn.receiver() {
        if receiver.mutable {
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
                Type::SliceRef(slice) => slice.mutable,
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
            ident == CxxString
                || (types.cxx.contains(ident)
                    && !types.structs.contains_key(ident)
                    && !types.enums.contains_key(ident)
                    && !(types.aliases.contains_key(ident)
                        && types.required_trivial.contains_key(ident)))
                || types.rust.contains(ident)
        }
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
    if receiver.shorthand {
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
            } else if Atom::from(&ident.rust) == Some(CxxString) {
                "C++ string".to_owned()
            } else if Atom::from(&ident.rust) == Some(Char) {
                "C char".to_owned()
            } else {
                ident.rust.to_string()
            }
        }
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
        Type::SliceRef(_) => "slice".to_owned(),
        Type::Fn(_) => "function pointer".to_owned(),
        Type::Void(_) => "()".to_owned(),
        Type::Array(_) => "array".to_owned(),
    }
}
