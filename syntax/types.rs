use crate::syntax::application::Kind;
use crate::syntax::attrs::OtherAttrs;
use crate::syntax::cfg::ComputedCfg;
use crate::syntax::improper::ImproperCtype;
use crate::syntax::instantiate::ImplKey;
use crate::syntax::map::{OrderedMap, UnorderedMap};
use crate::syntax::native::Codec;
use crate::syntax::native_type::NativeType;
use crate::syntax::query::TypeQuery;
use crate::syntax::report::Errors;
use crate::syntax::resolve::{Resolution, TypeNames};
use crate::syntax::set::UnorderedSet;
use crate::syntax::template;
use crate::syntax::trivial::{self, TrivialReason};
use crate::syntax::unpin::{self, UnpinReason};
use crate::syntax::visit::{self, Visit};
use crate::syntax::{
    Api, Atom, Enum, ExternFn, ExternType, Impl, Lifetimes, Pair, Struct, Type, TypeAlias, toposort,
};
use indexmap::map::Entry;
use proc_macro2::Ident;
use quote::ToTokens;

pub(crate) struct Types<'a> {
    pub all: OrderedMap<&'a Type, ComputedCfg<'a>>,
    pub structs: UnorderedMap<&'a Ident, &'a Struct>,
    pub enums: UnorderedMap<&'a Ident, &'a Enum>,
    pub cxx: UnorderedSet<&'a Ident>,
    pub rust: UnorderedSet<&'a Ident>,
    pub aliases: UnorderedMap<&'a Ident, &'a TypeAlias>,
    pub untrusted: UnorderedMap<&'a Ident, &'a ExternType>,
    pub required_trivial: UnorderedMap<&'a Ident, Vec<TrivialReason<'a>>>,
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub required_unpin: UnorderedMap<&'a Ident, UnpinReason<'a>>,
    pub impls: Implementations<'a>,
    pub imports: UnorderedMap<&'a Type, &'a syn::Path>,
    pub resolutions: UnorderedMap<&'a Ident, Resolution<'a>>,
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub associated_fn: UnorderedMap<&'a Ident, Vec<&'a ExternFn>>,
    pub struct_improper_ctypes: UnorderedSet<&'a Ident>,
    pub toposorted_structs: Vec<&'a Struct>,
    /// `#[cxx_template]` declarations by the Rust name of the template.
    pub templates: UnorderedMap<&'a Ident, &'a ExternType>,
    /// C++-only conversions never participate in bridge operation collection.
    pub codecs: OrderedMap<&'a Codec, NativeType>,
    /// Resolved `#[cxx_instance(...)]` template expressions.
    pub instances: Vec<NativeType>,
    /// Index into `instances` for each `#[cxx_instance(...)]` declaration, by
    /// the Rust name it introduces.
    pub instance_index: UnorderedMap<&'a Ident, usize>,
}

// A shared borrow of a tagged pointer must not contribute to the cfg of
// its owner. The build generator sees only retained declarations. The Rust
// generator also needs the complementary cfg when the owner is conditional.
pub(crate) struct Implementations<'a> {
    pub primary: OrderedMap<ImplKey<'a>, ConditionalImpl<'a>>,
    // A fallback is keyed by the full native pointer, including its kind.
    pub projections: OrderedMap<NativeType, (ImplKey<'a>, ComputedCfg<'a>)>,
}

#[cfg(not(proc_macro))]
impl<'a> Implementations<'a> {
    pub(crate) fn keys(&self) -> impl Iterator<Item = &ImplKey<'a>> {
        self.primary
            .keys()
            .chain((&self.projections).into_iter().map(|(_, (key, _))| key))
    }
}

pub(crate) struct ConditionalImpl<'a> {
    pub cfg: ComputedCfg<'a>,
    // None for implicit impls, which arise from using a generic type
    // instantiation in a struct field or function signature.
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub explicit_impl: Option<&'a Impl>,
}

impl<'a> Types<'a> {
    pub(crate) fn collect(cx: &mut Errors, apis: &'a [Api]) -> Self {
        let mut all = OrderedMap::new();
        let mut direct = OrderedMap::new();
        let mut operations = OrderedMap::new();
        let mut structs = UnorderedMap::new();
        let mut enums = UnorderedMap::new();
        let mut cxx = UnorderedSet::new();
        let mut rust = UnorderedSet::new();
        let mut aliases = UnorderedMap::new();
        let mut untrusted = UnorderedMap::new();
        let mut impls = OrderedMap::new();
        let mut providers = UnorderedMap::new();
        let mut resolutions = UnorderedMap::new();
        let mut associated_fn = UnorderedMap::new();
        let mut templates = UnorderedMap::new();
        let struct_improper_ctypes = UnorderedSet::new();
        let toposorted_structs = Vec::new();

        fn visit<'a>(
            all: &mut OrderedMap<&'a Type, ComputedCfg<'a>>,
            direct: &mut OrderedMap<&'a Type, ComputedCfg<'a>>,
            operations: &mut OrderedMap<&'a Type, ComputedCfg<'a>>,
            ty: &'a Type,
            cfg: impl Into<ComputedCfg<'a>>,
        ) {
            struct CollectTypes<'s, 'a> {
                all: &'s mut OrderedMap<&'a Type, ComputedCfg<'a>>,
                direct: &'s mut OrderedMap<&'a Type, ComputedCfg<'a>>,
                operations: &'s mut OrderedMap<&'a Type, ComputedCfg<'a>>,
                shared: bool,
                credential: bool,
                nested: bool,
                cfg: ComputedCfg<'a>,
            }

            impl<'s, 'a> Visit<'a> for CollectTypes<'s, 'a> {
                fn visit_type(&mut self, ty: &'a Type) {
                    match self.all.entry(ty) {
                        Entry::Vacant(entry) => {
                            entry.insert(self.cfg.clone());
                        }
                        Entry::Occupied(mut entry) => entry.get_mut().merge_or(self.cfg.clone()),
                    }
                    // A native credential needs the types, but cannot project
                    // a Rust borrow. Don't even instantiate reads of the target.
                    let credential = self.credential;
                    self.credential |= matches!(ty, Type::NativeRef(_));
                    let shared = self.shared;
                    self.shared = matches!(ty, Type::Ref(r) if !r.mutable);
                    let shared_handle = shared
                        && ty
                            .native_constructor()
                            .is_some_and(|p| p.pointer == crate::syntax::PointerMode::Tagged);
                    if !self.credential && !shared_handle {
                        self.operations
                            .entry(ty)
                            .and_modify(|c| c.merge_or(self.cfg.clone()))
                            .or_insert_with(|| self.cfg.clone());
                    }
                    // Only a direct upstream use requests the entire historical
                    // operation set. A dependency requests shared access.
                    let nested = self.nested;
                    if matches!(ty, Type::NativeRef(_)) {
                        self.nested = true;
                    } else if ty.uses_legacy_vector_owner() {
                        // The upstream unique_ptr representation needs the
                        // vector target implementation even below a container.
                        self.nested = false;
                    } else if !nested && ty.is_native_container() {
                        self.direct
                            .entry(ty)
                            .and_modify(|c| c.merge_or(self.cfg.clone()))
                            .or_insert_with(|| self.cfg.clone());
                        self.nested = true;
                    }
                    visit::visit_type(self, ty);
                    self.nested = nested;
                    self.shared = shared;
                    self.credential = credential;
                }
            }

            let mut visitor = CollectTypes {
                all,
                direct,
                operations,
                shared: false,
                credential: false,
                nested: false,
                cfg: cfg.into(),
            };
            visitor.visit_type(ty);
        }

        let mut add_resolution =
            |name: &'a Pair, attrs: &'a OtherAttrs, generics: &'a Lifetimes| {
                resolutions.insert(
                    &name.rust,
                    Resolution {
                        name,
                        attrs,
                        generics,
                    },
                );
            };

        let mut type_names = UnorderedSet::new();
        let mut function_names = UnorderedSet::new();
        for api in apis {
            // The same identifier is permitted to be declared as both a shared
            // enum and extern C++ type, or shared struct and extern C++ type.
            // That indicates to not emit the C++ enum/struct definition because
            // it's defined by the included headers already.
            //
            // All other cases of duplicate identifiers are reported as an error.
            match api {
                Api::Include(_) => {}
                Api::Struct(strct) => {
                    let ident = &strct.name.rust;
                    if !type_names.insert(ident)
                        && (!cxx.contains(ident)
                            || structs.contains_key(ident)
                            || enums.contains_key(ident))
                    {
                        // If already declared as a struct or enum, or if
                        // colliding with something other than an extern C++
                        // type, then error.
                        duplicate_name(cx, strct, ItemName::Type(ident));
                    }
                    structs.insert(&strct.name.rust, strct);
                    for field in &strct.fields {
                        let cfg = ComputedCfg::all(&strct.cfg, &field.cfg);
                        visit(&mut all, &mut direct, &mut operations, &field.ty, cfg);
                    }
                    add_resolution(&strct.name, &strct.attrs, &strct.generics);
                }
                Api::Enum(enm) => {
                    match all.entry(&enm.repr.repr_type) {
                        Entry::Vacant(entry) => {
                            entry.insert(ComputedCfg::Leaf(&enm.cfg));
                        }
                        Entry::Occupied(mut entry) => entry.get_mut().merge_or(&enm.cfg),
                    }
                    let ident = &enm.name.rust;
                    if !type_names.insert(ident)
                        && (!cxx.contains(ident)
                            || structs.contains_key(ident)
                            || enums.contains_key(ident))
                    {
                        // If already declared as a struct or enum, or if
                        // colliding with something other than an extern C++
                        // type, then error.
                        duplicate_name(cx, enm, ItemName::Type(ident));
                    }
                    enums.insert(ident, enm);
                    add_resolution(&enm.name, &enm.attrs, &enm.generics);
                }
                Api::CxxType(ety) if ety.template.is_some() => {
                    // A template is not a type of its own. Only its instances
                    // are usable, and they are resolved below once every name
                    // has been collected.
                    let ident = &ety.name.rust;
                    if !type_names.insert(ident) {
                        duplicate_name(cx, ety, ItemName::Type(ident));
                    }
                    templates.insert(ident, ety);
                }
                Api::CxxType(ety) => {
                    let ident = &ety.name.rust;
                    if !type_names.insert(ident)
                        && (cxx.contains(ident)
                            || !structs.contains_key(ident) && !enums.contains_key(ident))
                    {
                        // If already declared as an extern C++ type, or if
                        // colliding with something which is neither struct nor
                        // enum, then error.
                        duplicate_name(cx, ety, ItemName::Type(ident));
                    }
                    cxx.insert(ident);
                    if !ety.trusted {
                        untrusted.insert(ident, ety);
                    }
                    add_resolution(&ety.name, &ety.attrs, &ety.generics);
                }
                Api::RustType(ety) => {
                    let ident = &ety.name.rust;
                    if !type_names.insert(ident) {
                        duplicate_name(cx, ety, ItemName::Type(ident));
                    }
                    rust.insert(ident);
                    add_resolution(&ety.name, &ety.attrs, &ety.generics);
                }
                Api::CxxFunction(efn) | Api::RustFunction(efn) => {
                    // Note: duplication of the C++ name is fine because C++ has
                    // function overloading.
                    // Native methods are emitted as Rust free functions.
                    let self_type = efn
                        .self_type()
                        .filter(|_| !efn.receiver().is_some_and(|r| r.native.is_some()));
                    if let Some(self_type) = self_type {
                        associated_fn
                            .entry(self_type)
                            .or_insert_with(Vec::new)
                            .push(efn);
                    }
                    if !self_type.is_some_and(|self_type| self_type == "Self")
                        && !function_names.insert((self_type, &efn.name.rust))
                    {
                        duplicate_name(cx, efn, ItemName::Function(self_type, &efn.name.rust));
                    }
                    for arg in &efn.args {
                        visit(&mut all, &mut direct, &mut operations, &arg.ty, &efn.cfg);
                    }
                    if let Some(ret) = &efn.ret {
                        visit(&mut all, &mut direct, &mut operations, ret, &efn.cfg);
                    }
                }
                Api::TypeAlias(alias) => {
                    let ident = &alias.name.rust;
                    if !type_names.insert(ident) {
                        duplicate_name(cx, alias, ItemName::Type(ident));
                    }
                    cxx.insert(ident);
                    aliases.insert(ident, alias);
                    add_resolution(&alias.name, &alias.attrs, &alias.generics);
                }
                Api::Impl(imp) => {
                    visit(&mut all, &mut direct, &mut operations, &imp.ty, &imp.cfg);
                }
            }
        }

        let mut codecs = OrderedMap::new();
        let (instances, instance_index) =
            template::resolve_instances(cx, apis, &templates, &resolutions, &rust, &mut codecs);
        let type_names = TypeNames {
            resolutions: &resolutions,
            instances: &instances,
            instance_index: &instance_index,
        };

        for api in apis {
            if let Api::Impl(imp) = api
                && let Some(key) = imp.ty.impl_key(&type_names)
            {
                if let Some(source) = &imp.reuse {
                    if !can_reuse(&imp.ty) {
                        cx.error(imp, "#[cxx_reuse] requires a nested standard type; use a type alias for a named leaf");
                        continue;
                    }
                    if !matches!(imp.cfg, crate::syntax::cfg::CfgExpr::Unconditional) {
                        cx.error(
                            imp,
                            "put cfg on the bridge when selecting an external implementation",
                        );
                        continue;
                    }
                    import_operations(cx, &imp.ty, source, &type_names, &mut providers);
                }
                if let ImplKey::NativeRead(read) = &key
                    && imp.reuse.is_none()
                    && matches!(&imp.ty, Type::Apply(a) if a.kind.lookup())
                {
                    impls.insert(ImplKey::Lookup(read.clone()), ConditionalImpl::from(imp));
                }
                // A separate key keeps the write capability on its own cfg,
                // independent of all implicit readers of the same type.
                if imp.reserve
                    && let ImplKey::VectorRead(vector) = &key
                {
                    impls.insert(
                        ImplKey::VectorReserve(vector.clone()),
                        ConditionalImpl::from(imp),
                    );
                }
                let extension = key.inner().is_native_container()
                    || key.inner().rust_container()
                    || matches!(key, ImplKey::VectorRead(_) | ImplKey::CxxOptional(_));
                if let Some(prev) = impls.insert(key, ConditionalImpl::from(imp))
                    && extension
                    && prev.cfg == ComputedCfg::Leaf(&imp.cfg)
                {
                    cx.error(
                        imp,
                        "duplicate explicit implementation for the same native operation",
                    );
                }
            }
        }

        // The generators look up the source by the spelling at each use site,
        // but aliases of the same specialization must agree on the provider.
        let mut imports = UnorderedMap::new();
        if apis
            .iter()
            .any(|api| matches!(api, Api::Impl(imp) if imp.reuse.is_some()))
        {
            for ty in all.keys().copied() {
                if let Some(key) = ty.impl_key(&type_names)
                    && let Some(&source) = providers.get(&key)
                {
                    imports.insert(ty, source);
                }
            }
        }

        // All these APIs may contain types passed by value. We need to ensure
        // we check that this is permissible. We do this _after_ scanning all
        // the APIs above, in case some function or struct references a type
        // which is declared subsequently.
        let required_trivial = trivial::required_trivial_reasons(
            apis,
            &all,
            &structs,
            &enums,
            &cxx,
            &aliases,
            &impls,
            &type_names,
        );

        let required_unpin =
            unpin::required_unpin_reasons(apis, &all, &structs, &enums, &cxx, &aliases);

        let mut types = Types {
            all,
            structs,
            enums,
            cxx,
            rust,
            aliases,
            untrusted,
            required_trivial,
            required_unpin,
            impls: Implementations {
                primary: impls,
                projections: OrderedMap::new(),
            },
            imports,
            resolutions,
            associated_fn,
            struct_improper_ctypes,
            toposorted_structs,
            templates,
            codecs,
            instances,
            instance_index,
        };

        types.toposorted_structs = toposort::sort(cx, apis, &types);

        for (ty, cfg) in &operations {
            let Some(key) = ty.impl_key(&types.type_names()) else {
                continue;
            };
            if !key.is_implicit_impl_ok(&types) {
                continue;
            }
            let mut request = |key, cfg: &ComputedCfg<'a>| match types.impls.primary.entry(key) {
                Entry::Vacant(entry) => {
                    entry.insert(ConditionalImpl::from(cfg.clone()));
                }
                Entry::Occupied(mut entry) => entry.get_mut().cfg.merge_or(cfg.clone()),
            };
            if let ImplKey::CxxVector(vector) = key {
                if let Some(full) = direct.get(ty) {
                    // Only direct upstream uses authorize its full operation set.
                    // When those uses are cfg-disabled the nested reads remain.
                    if full != cfg {
                        request(ImplKey::VectorRead(vector.clone()), cfg);
                    }
                    request(ImplKey::CxxVector(vector), full);
                } else {
                    request(ImplKey::VectorRead(vector), cfg);
                }
            } else {
                request(key, cfg);
            }
        }

        for api in apis {
            if let Api::Impl(imp) = api
                && imp.reuse.is_none()
                && let Some(provider) = types.imports.get(&imp.ty)
            {
                cx.error(
                    imp,
                    format!(
                        "a native operation cannot be both imported and defined locally: `{}` from `{}`",
                        NativeType::resolve(&imp.ty, &types.type_names()).unwrap().to_fully_qualified(),
                        provider.to_token_stream(),
                    ),
                );
            }
        }

        // The parser classifies extension pointers before cfg stripping. If
        // a factory disappears, request just the projection of the remaining
        // borrow. Reuse any projection already needed by a nested occurrence.
        for (ty, cfg) in &types.all {
            let Type::Ref(r) = ty else { continue };
            if r.mutable
                || !r
                    .inner
                    .native_constructor()
                    .is_some_and(|p| p.pointer == crate::syntax::PointerMode::Tagged)
            {
                continue;
            }
            let names = types.type_names();
            let Some(owner) = r.inner.impl_key(&names) else {
                continue;
            };
            if !owner.is_implicit_impl_ok(&types) && !types.impls.primary.contains_key(&owner) {
                continue;
            }
            if let Some(full) = types.impls.primary.get(&owner)
                && (full.cfg == *cfg
                    || matches!(
                        full.cfg,
                        ComputedCfg::Leaf(crate::syntax::cfg::CfgExpr::Unconditional)
                    ))
            {
                continue;
            }
            let Some(identity) = NativeType::resolve(&r.inner, &names) else {
                continue;
            };
            let mut key = owner.key().clone();
            key.symbol = crate::syntax::mangle::instance(&identity);
            if let Some(read) = types
                .impls
                .primary
                .keys()
                .find(|k| matches!(k, ImplKey::PointerRead(p) if p.symbol == key.symbol))
            {
                let read = read.key().clone();
                types
                    .impls
                    .primary
                    .entry(ImplKey::PointerRead(read))
                    .and_modify(|c| c.cfg.merge_or(cfg.clone()));
                continue;
            }
            types
                .impls
                .projections
                .entry(identity)
                .and_modify(|(_, existing)| existing.merge_or(cfg.clone()))
                .or_insert((ImplKey::PointerRead(key), cfg.clone()));
        }

        let mut unresolved_structs = types.structs.keys();
        let mut new_information = true;
        while new_information {
            new_information = false;
            unresolved_structs.retain(|ident| {
                let mut retain = false;
                for var in &types.structs[ident].fields {
                    if match types.determine_improper_ctype(&var.ty) {
                        ImproperCtype::Depends(inner) => {
                            retain = true;
                            types.struct_improper_ctypes.contains(inner)
                        }
                        ImproperCtype::Definite(improper) => improper,
                    } {
                        types.struct_improper_ctypes.insert(ident);
                        new_information = true;
                        return false;
                    }
                }
                // If all fields definite false, remove from unresolved_structs.
                retain
            });
        }

        types
    }

    pub(crate) fn needs_indirect_abi(&self, ty: impl Into<TypeQuery<'a>>) -> bool {
        let ty = ty.into();
        match ty {
            TypeQuery::RustBox
            | TypeQuery::UniquePtr
            | TypeQuery::Ref(_)
            | TypeQuery::Ptr(_)
            | TypeQuery::Str
            | TypeQuery::Fn
            | TypeQuery::SliceRef => false,
            TypeQuery::Array(_) => true,
            _ => !self.is_guaranteed_pod(ty) || self.is_considered_improper_ctype(ty),
        }
    }

    // Types that trigger rustc's default #[warn(improper_ctypes)] lint, even if
    // they may be otherwise unproblematic to mention in an extern signature.
    // For example in a signature like `extern "C" fn(*const String)`, rustc
    // refuses to believe that C could know how to supply us with a pointer to a
    // Rust String, even though C could easily have obtained that pointer
    // legitimately from a Rust call.
    pub(crate) fn is_considered_improper_ctype(&self, ty: impl Into<TypeQuery<'a>>) -> bool {
        match self.determine_improper_ctype(ty) {
            ImproperCtype::Definite(improper) => improper,
            ImproperCtype::Depends(ident) => self.struct_improper_ctypes.contains(ident),
        }
    }

    // Types which we need to assume could possibly exist by value on the Rust
    // side.
    pub(crate) fn is_maybe_trivial(&self, ty: &Type) -> bool {
        match ty {
            Type::Ident(named_type) => {
                let ident = &named_type.rust;
                self.structs.contains_key(ident)
                    || self.enums.contains_key(ident)
                    || self.aliases.contains_key(ident)
            }
            _ => false,
        }
    }

    // An extern alias can refer to an opaque Rust type from another bridge.
    // Only rustc can verify the RustType impl for the aliased target.
    pub(crate) fn arc_target_alias<'t>(&self, ty: &'t Type) -> Option<&'t Ident> {
        if let Type::Apply(a) = ty
            && matches!(a.kind, Kind::Arc | Kind::Weak)
            && let [Type::Ident(target)] = a.args.as_slice()
            && self.aliases.contains_key(&target.rust)
            && !self.instance_index.contains_key(&target.rust)
            && Atom::from(&target.rust).is_none()
        {
            return Some(&target.rust);
        }
        None
    }

    pub(crate) fn contains_elided_lifetime(&self, ty: &Type) -> bool {
        match ty {
            Type::Apply(a) => a.args.iter().any(|t| self.contains_elided_lifetime(t)),
            Type::Ident(id) if ty.string_view().is_some() => {
                id.generics.lifetimes.iter().any(|l| l.ident == "_")
            }
            Type::Ident(ty) => {
                Atom::from(&ty.rust).is_none()
                    && ty.generics.lifetimes.len()
                        != self.resolve(&ty.rust).generics.lifetimes.len()
            }
            Type::RustBox(ty)
            | Type::RustVec(ty)
            | Type::UniquePtr(ty)
            | Type::SharedPtr(ty)
            | Type::WeakPtr(ty)
            | Type::CxxVector(ty)
            | Type::CxxOptional(ty) => self.contains_elided_lifetime(&ty.inner),
            // The raw pointer ABI never names the capability lifetime.
            Type::NativeRef(_) => false,
            Type::Ref(ty) => ty.lifetime.is_none() || self.contains_elided_lifetime(&ty.inner),
            Type::Ptr(ty) => self.contains_elided_lifetime(&ty.inner),
            Type::Str(ty) => ty.lifetime.is_none(),
            Type::Span(ty) | Type::SliceRef(ty) => {
                ty.lifetime.is_none() || self.contains_elided_lifetime(&ty.inner)
            }
            Type::Array(ty) => self.contains_elided_lifetime(&ty.inner),
            Type::Fn(_) | Type::Void(_) => false,
        }
    }

    /// Whether the current module is responsible for generic type
    /// instantiations pertaining to the given type.
    pub(crate) fn is_local(&self, ty: &Type) -> bool {
        match ty {
            Type::Ident(ident) => {
                Atom::from(&ident.rust).is_none() && !self.aliases.contains_key(&ident.rust)
            }
            Type::RustBox(ty1) => {
                // https://doc.rust-lang.org/reference/glossary.html#fundamental-type-constructors
                // "Any time a type T is considered local [...] Box<T> [... is]
                // also considered local."
                self.is_local(&ty1.inner)
            }
            Type::Apply(_)
            | Type::Array(_)
            | Type::CxxVector(_)
            | Type::CxxOptional(_)
            | Type::Fn(_)
            | Type::Void(_)
            | Type::RustVec(_)
            | Type::UniquePtr(_)
            | Type::SharedPtr(_)
            | Type::WeakPtr(_)
            | Type::NativeRef(_)
            | Type::Ref(_)
            | Type::Ptr(_)
            | Type::Str(_)
            | Type::Span(_)
            | Type::SliceRef(_) => false,
        }
    }
}

impl<'t, 'a> IntoIterator for &'t Types<'a> {
    type Item = &'a Type;
    type IntoIter = std::iter::Copied<indexmap::map::Keys<'t, &'a Type, ComputedCfg<'a>>>;
    fn into_iter(self) -> Self::IntoIter {
        self.all.keys().copied()
    }
}

impl<'a> From<ComputedCfg<'a>> for ConditionalImpl<'a> {
    fn from(cfg: ComputedCfg<'a>) -> Self {
        ConditionalImpl {
            cfg,
            explicit_impl: None,
        }
    }
}

impl<'a> From<&'a Impl> for ConditionalImpl<'a> {
    fn from(imp: &'a Impl) -> Self {
        ConditionalImpl {
            cfg: ComputedCfg::Leaf(&imp.cfg),
            explicit_impl: Some(imp),
        }
    }
}

// A named leaf already carries its provider through the extern type alias.
// Flat runtime operations and upstream handles keep their original ABI.
fn can_reuse(ty: &Type) -> bool {
    ty.native_application()
        || ty.rust_container()
        || ty.native_constructor().is_some_and(|node| {
            node.needs_marker() && (ty.leaf().is_atom() || ty.leaf().native_application())
        })
}

// Visit the already classified operations, including all ordered arguments.
// A nested smart pointer is a PointerRead, never an implicit owner request.
fn import_operations<'a>(
    cx: &mut Errors,
    ty: &'a Type,
    source: &'a syn::Path,
    names: &TypeNames,
    providers: &mut UnorderedMap<ImplKey<'a>, &'a syn::Path>,
) {
    if can_reuse(ty)
        && let Some(key) = ty.impl_key(names)
        && let Some(previous) = providers.insert(key, source)
        && previous.to_token_stream().to_string() != source.to_token_stream().to_string()
    {
        cx.error(
            source,
            format!(
                "conflicting providers for the same native operation on `{}`: `{}` and `{}`",
                NativeType::resolve(ty, names).unwrap().to_fully_qualified(),
                previous.to_token_stream(),
                source.to_token_stream(),
            ),
        );
        cx.error(previous, "first provider selected here");
    }
    match ty {
        Type::Apply(app) => {
            for arg in &app.args {
                import_operations(cx, arg, source, names, providers);
            }
        }
        _ => {
            if let Some(node) = ty.native_constructor() {
                import_operations(cx, &node.inner, source, names, providers);
            }
        }
    }
}

enum ItemName<'a> {
    Type(&'a Ident),
    Function(Option<&'a Ident>, &'a Ident),
}

fn duplicate_name(cx: &mut Errors, sp: impl ToTokens, name: ItemName) {
    let description = match name {
        ItemName::Type(name) => format!("type `{}`", name),
        ItemName::Function(Some(self_type), name) => {
            format!("associated function `{}::{}`", self_type, name)
        }
        ItemName::Function(None, name) => format!("function `{}`", name),
    };
    let msg = format!("the {} is defined multiple times", description);
    cx.error(sp, msg);
}
