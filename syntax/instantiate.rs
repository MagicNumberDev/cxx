use crate::syntax::application::Constructor;
use crate::syntax::native_type::NativeType;
use crate::syntax::resolve::TypeNames;
use crate::syntax::set::UnorderedSet;
use crate::syntax::types::Types;
use crate::syntax::{Api, PointerMode, Symbol, Ty1, Type, mangle};
use proc_macro2::{Ident, Span};
use std::hash::{Hash, Hasher};

#[derive(PartialEq, Eq, Hash)]
pub(crate) enum ImplKey<'a> {
    RustBox(NamedImplKey<'a>),
    RustVec(NamedImplKey<'a>),
    UniquePtr(NamedImplKey<'a>),
    SharedPtr(NamedImplKey<'a>),
    WeakPtr(NamedImplKey<'a>),
    PointerRead(NamedImplKey<'a>),
    NativeRead(NamedImplKey<'a>),
    Lookup(NamedImplKey<'a>),
    VectorRead(NamedImplKey<'a>),
    VectorReserve(NamedImplKey<'a>),
    CxxVector(NamedImplKey<'a>),
    CxxOptional(NamedImplKey<'a>),
}

impl<'a> ImplKey<'a> {
    /// Whether to produce FFI symbols instantiating the given generic type even
    /// when an explicit `impl Foo<T> {}` is not present in the current bridge.
    ///
    /// The main consideration is that the same instantiation must not be
    /// present in two places, which is accomplished using trait impls and the
    /// orphan rule. Every instantiation of a C++ template like `CxxVector<T>`
    /// and Rust generic type like `Vec<T>` requires the implementation of
    /// traits defined by the `cxx` crate for some local type or for a
    /// fundamental type like `Box<LocalType>`.
    pub(crate) fn is_implicit_impl_ok(&self, types: &Types) -> bool {
        // TODO: relax this for Rust generics to allow Vec<Vec<T>> etc.
        let inner = self.inner();
        if inner.rust_container() {
            return true;
        }
        if inner.is_native_container() || matches!(self, ImplKey::PointerRead(_)) {
            if let ImplKey::UniquePtr(key) = self
                && key
                    .outer
                    .uses_builtin_owner_abi(|id| types.instance_index.contains_key(id))
            {
                // Upstream vector owners and precompiled optional operations.
                return false;
            }
            let leaf = inner.leaf();
            return types.is_local(leaf) || leaf.is_atom() || leaf.native_application();
        }
        types.is_local(inner)
    }

    /// Returns the type argument in the generic instantiation described by
    /// `self`. For example, if `self` represents `UniquePtr<u32>` then this
    /// will return `u32`.
    pub(crate) fn inner(&self) -> &'a Type {
        self.key().inner
    }

    pub(crate) fn key(&self) -> &NamedImplKey<'a> {
        match self {
            ImplKey::RustBox(key)
            | ImplKey::RustVec(key)
            | ImplKey::UniquePtr(key)
            | ImplKey::SharedPtr(key)
            | ImplKey::WeakPtr(key)
            | ImplKey::NativeRead(key)
            | ImplKey::Lookup(key)
            | ImplKey::PointerRead(key)
            | ImplKey::VectorRead(key)
            | ImplKey::VectorReserve(key)
            | ImplKey::CxxVector(key)
            | ImplKey::CxxOptional(key) => key,
        }
    }
}

#[derive(Clone)]
pub(crate) struct NamedImplKey<'a> {
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub begin_span: Span,
    /// Linkage identity of the operation, including the pointer kind for reads.
    pub symbol: Symbol,
    identity: NativeType,
    /// Generic type - e.g. `UniquePtr<u8>`.
    pub outer: &'a Type,
    /// Generic type argument - e.g. `u8` from `UniquePtr<u8>`.
    pub inner: &'a Type,
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub end_span: Span,
}

/// Choose a Rust coherence witness for pointers to foreign constructors.
/// Resolve this once for every occurrence, including arguments, fields and
/// callbacks. Type tokens and operation impls must name exactly the same tag.
pub(crate) fn assign_pointer_markers(apis: &mut [Api]) {
    let mut instances = UnorderedSet::new();
    for api in &*apis {
        match api {
            Api::CxxType(t) if t.instance.is_some() => {
                instances.insert(t.name.rust.clone());
            }
            Api::TypeAlias(t) if t.instance.is_some() => {
                instances.insert(t.name.rust.clone());
            }
            _ => {}
        }
    }
    fn pointer_mode(ty: &Ty1, instances: &UnorderedSet<Ident>, nested: bool) -> PointerMode {
        if nested {
            return PointerMode::Borrowed;
        }
        if ty
            .constructor()
            .is_some_and(Constructor::adopts_builtin_owner)
            && ty.inner.has_builtin_owner(|id| instances.contains(id))
        {
            PointerMode::Default
        } else if ty.inner.is_native_container() {
            PointerMode::Tagged
        } else {
            PointerMode::Default
        }
    }
    fn mark(ty: &mut Type, instances: &UnorderedSet<Ident>, nested: bool) {
        let native = ty.is_native_container() || matches!(ty, Type::NativeRef(_));
        let child = match ty {
            Type::Apply(a) => {
                for arg in &mut a.args {
                    mark(arg, instances, nested || a.kind.native());
                }
                return;
            }
            Type::UniquePtr(t) | Type::SharedPtr(t) | Type::WeakPtr(t) => {
                t.pointer = pointer_mode(t, instances, nested);
                &mut t.inner
            }
            Type::CxxVector(t) | Type::CxxOptional(t) | Type::RustBox(t) | Type::RustVec(t) => {
                &mut t.inner
            }
            Type::NativeRef(t) => &mut t.inner,
            Type::Ref(t) => &mut t.inner,
            Type::Ptr(t) => &mut t.inner,
            Type::Span(t) | Type::SliceRef(t) => &mut t.inner,
            Type::Array(t) => &mut t.inner,
            Type::Fn(sig) => {
                signature(sig, instances);
                return;
            }
            Type::Ident(_) | Type::Str(_) | Type::Void(_) => return,
        };
        mark(child, instances, nested || native);
    }
    fn signature(sig: &mut crate::syntax::Signature, instances: &UnorderedSet<Ident>) {
        for v in &mut sig.args {
            mark(&mut v.ty, instances, false);
        }
        if let Some(ret) = &mut sig.ret {
            mark(ret, instances, false);
        }
    }
    // A shared borrow of an extension pointer needs only a projection. If
    // this bridge also owns the very same handle, keep its Rust type usable
    // at both sites (e.g. pass a factory result back by reference).
    struct Uses<'a> {
        owners: UnorderedSet<&'a Ty1>,
        borrows: Vec<&'a mut Ty1>,
    }
    impl<'a> Uses<'a> {
        fn collect(&mut self, ty: &'a mut Type) {
            match ty {
                Type::Apply(a) if a.kind.value() => {
                    for arg in &mut a.args {
                        self.collect(arg);
                    }
                }
                Type::Fn(sig) => self.signature(sig),
                Type::Ref(r) => {
                    if r.mutable {
                        self.collect(&mut r.inner);
                    } else if let Some(ptr) = r.inner.smart_pointer_mut()
                        && ptr.pointer == PointerMode::Tagged
                    {
                        self.borrows.push(ptr);
                    }
                }
                Type::UniquePtr(ptr) | Type::SharedPtr(ptr) | Type::WeakPtr(ptr)
                    if ptr.pointer == PointerMode::Tagged =>
                {
                    self.owners.insert(ptr);
                }
                _ => {}
            }
        }

        fn signature(&mut self, sig: &'a mut crate::syntax::Signature) {
            for arg in &mut sig.args {
                self.collect(&mut arg.ty);
            }
            if let Some(ret) = &mut sig.ret {
                self.collect(ret);
            }
        }
    }
    let mut uses = Uses {
        owners: UnorderedSet::new(),
        borrows: Vec::new(),
    };
    for api in apis {
        match api {
            Api::Struct(s) => {
                for v in &mut s.fields {
                    mark(&mut v.ty, &instances, false);
                    uses.collect(&mut v.ty);
                }
            }
            Api::CxxFunction(f) | Api::RustFunction(f) => {
                signature(&mut f.sig, &instances);
                uses.signature(&mut f.sig);
            }
            Api::Impl(i) => {
                mark(&mut i.ty, &instances, false);
                uses.collect(&mut i.ty);
            }
            _ => {}
        }
    }
    for ptr in uses.borrows {
        if !uses.owners.contains(&*ptr) {
            ptr.pointer = PointerMode::Borrowed;
        }
    }
}

impl Ty1 {
    pub(crate) fn needs_marker(&self) -> bool {
        self.pointer == PointerMode::Borrowed || self.inner.is_native_container()
    }

    pub(crate) fn pointer_kind(&self) -> proc_macro2::Ident {
        quote::format_ident!("{}Kind", self.name)
    }

    // Standard-only expressions have no downstream local leaf. Give each
    // operation a local, zero-sized Rust witness. The length-prefixed path
    // records constructor boundaries and contains no Rust aliases. This name
    // is only used for re-exporting a witness, never for linkage or equality.
    #[cfg_attr(not(proc_macro), allow(dead_code))]
    pub(crate) fn standard_marker(&self) -> proc_macro2::Ident {
        use std::fmt::Write;
        let mut name = String::from("cxxbridgeOps");
        if self.pointer == PointerMode::Borrowed {
            name.push_str("Read");
        }
        let mut node = self;
        loop {
            let native = NativeType::constructor(&node.name).unwrap();
            for segment in &native.name {
                write!(name, "_{}{segment}", segment.len()).unwrap();
            }
            if let Some(child) = node.inner.native_constructor() {
                node = child;
            } else {
                if let Type::Ident(id) = &node.inner {
                    let atom = crate::syntax::Atom::from(&id.rust).unwrap();
                    for segment in &NativeType::atom(atom).name {
                        write!(name, "_{}{segment}", segment.len()).unwrap();
                    }
                }
                return proc_macro2::Ident::new(&name, Span::call_site());
            }
        }
    }
}

impl Type {
    // Whether this native constructor has an owner ABI supplied by the
    // upstream runtime instead of a bridge-generated tagged implementation.
    pub(crate) fn has_builtin_owner(&self, is_instance: impl Fn(&Ident) -> bool) -> bool {
        let Some(constructor) = self.constructor() else {
            return false;
        };
        let Some(owner) = constructor.builtin_owner() else {
            return false;
        };
        let Some(inner) = constructor.inner(self) else {
            return false;
        };
        owner.applies(inner, is_instance)
    }

    pub(crate) fn uses_builtin_owner_abi(&self, is_instance: impl Fn(&Ident) -> bool) -> bool {
        self.native_constructor().is_some_and(|ptr| {
            ptr.pointer == PointerMode::Default
                && ptr
                    .constructor()
                    .is_some_and(Constructor::adopts_builtin_owner)
                && ptr.inner.has_builtin_owner(is_instance)
        })
    }

    pub(crate) fn uses_legacy_vector_owner(&self) -> bool {
        self.native_constructor().is_some_and(|ptr| {
            ptr.pointer == PointerMode::Default
                && ptr
                    .constructor()
                    .is_some_and(Constructor::adopts_builtin_owner)
                && ptr
                    .inner
                    .constructor()
                    .is_some_and(Constructor::has_legacy_vector_ops)
        })
    }

    fn smart_pointer_mut(&mut self) -> Option<&mut Ty1> {
        match self {
            Type::UniquePtr(t) | Type::SharedPtr(t) | Type::WeakPtr(t) => Some(t),
            _ => None,
        }
    }

    pub(crate) fn leaf(&self) -> &Self {
        let mut ty = self;
        while let Some(t) = ty.native_constructor() {
            ty = &t.inner;
        }
        ty
    }

    pub(crate) fn impl_key(&self, types: &TypeNames) -> Option<ImplKey> {
        if let Type::Apply(a) = self
            && (a.kind.native() || a.kind.rust_container())
        {
            let identity = NativeType::resolve(self, types)?;
            return Some(ImplKey::NativeRead(NamedImplKey {
                begin_span: a.name.span(),
                end_span: a.name.span(),
                symbol: mangle::instance(&identity),
                identity,
                // Operations belong to the whole specialization. Selecting
                // a particular key/value leaf would misassign ownership.
                outer: self,
                inner: self,
            }));
        }
        if let Some(ty) = self.native_constructor()
            && ty.pointer == PointerMode::Borrowed
        {
            // One operation for all pointer kinds. Its identity includes
            // the constructor so unique and shared never alias each other.
            let identity = NativeType::resolve(self, types)?;
            return Some(ImplKey::PointerRead(NamedImplKey {
                begin_span: ty.name.span(),
                symbol: mangle::instance(&identity),
                identity,
                outer: self,
                inner: &ty.inner,
                end_span: ty.rangle.span,
            }));
        }
        match self {
            Type::RustBox(ty) => Some(ImplKey::RustBox(NamedImplKey::new(self, ty, types)?)),
            Type::RustVec(ty) => Some(ImplKey::RustVec(NamedImplKey::new(self, ty, types)?)),
            Type::UniquePtr(ty) => Some(ImplKey::UniquePtr(NamedImplKey::new(self, ty, types)?)),
            Type::SharedPtr(ty) => Some(ImplKey::SharedPtr(NamedImplKey::new(self, ty, types)?)),
            Type::WeakPtr(ty) => Some(ImplKey::WeakPtr(NamedImplKey::new(self, ty, types)?)),
            Type::CxxVector(ty) => {
                let key = NamedImplKey::new(self, ty, types)?;
                if self.has_builtin_owner(|id| types.instance(id).is_some()) {
                    Some(ImplKey::CxxVector(key))
                } else {
                    Some(ImplKey::VectorRead(key))
                }
            }
            Type::CxxOptional(ty) => {
                Some(ImplKey::CxxOptional(NamedImplKey::new(self, ty, types)?))
            }
            _ => None,
        }
    }
}

impl<'a> PartialEq for NamedImplKey<'a> {
    fn eq(&self, other: &Self) -> bool {
        self.identity == other.identity
    }
}

impl<'a> Eq for NamedImplKey<'a> {}

impl<'a> Hash for NamedImplKey<'a> {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        self.identity.hash(hasher);
    }
}

impl<'a> NamedImplKey<'a> {
    fn new(outer: &'a Type, ty1: &'a Ty1, types: &TypeNames) -> Option<Self> {
        let inner = &ty1.inner;
        let identity = NativeType::resolve(inner, types)?;
        let symbol = if inner.is_native_container()
            && !outer
                .constructor()
                .is_some_and(Constructor::adopts_builtin_owner)
        {
            mangle::instance(&identity)
        } else {
            mangle::typename(inner, types)?
        };
        Some(NamedImplKey {
            identity,
            symbol,
            begin_span: ty1.name.span(),
            outer,
            inner,
            end_span: ty1.rangle.span,
        })
    }
}
