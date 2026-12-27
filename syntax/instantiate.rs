use crate::syntax::native_type::NativeType;
use crate::syntax::resolve::TypeNames;
use crate::syntax::types::Types;
use crate::syntax::{Api, PointerMode, Symbol, Ty1, Type, mangle};
use proc_macro2::Span;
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
                && key.outer.native_constructor().unwrap().pointer == PointerMode::Default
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
    use crate::syntax::set::UnorderedSet;
    use proc_macro2::Ident;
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
    fn mark(ty: &mut Type, instances: &UnorderedSet<Ident>, nested: bool) {
        let native = ty.is_native_container() || matches!(ty, Type::NativeRef(_));
        let child = match ty {
            Type::Apply(a) => {
                for arg in &mut a.args {
                    mark(arg, instances, nested || a.kind.native());
                }
                return;
            }
            // A member of another native object is only projected. Its
            // C++ owner is responsible for the lifetime of the handle.
            Type::UniquePtr(t) | Type::SharedPtr(t) | Type::WeakPtr(t) if nested => {
                t.pointer = PointerMode::Borrowed;
                &mut t.inner
            }
            Type::UniquePtr(t) => {
                // Output adapters for pre-existing specializations only.
                t.pointer = match &t.inner {
                    Type::CxxVector(v) if matches!(&v.inner, Type::Ident(i) if !instances.contains(&i.rust)) => {
                        PointerMode::Default
                    }
                    Type::CxxOptional(o) if o.inner.is_atom() => PointerMode::Default,
                    target if target.is_native_container() => PointerMode::Tagged,
                    _ => PointerMode::Default,
                };
                &mut t.inner
            }
            Type::SharedPtr(t) | Type::WeakPtr(t) => {
                if t.inner.is_native_container() {
                    t.pointer = PointerMode::Tagged;
                }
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
    for api in apis {
        match api {
            Api::Struct(s) => {
                for v in &mut s.fields {
                    mark(&mut v.ty, &instances, false);
                }
            }
            Api::CxxFunction(f) | Api::RustFunction(f) => signature(&mut f.sig, &instances),
            Api::Impl(i) => mark(&mut i.ty, &instances, false),
            _ => {}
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
    // This is the one nested shape supported by the upstream ABI. It
    // requests the original vector operations, including pointer ownership.
    pub(crate) fn uses_legacy_vector_owner(&self) -> bool {
        matches!(self, Type::UniquePtr(p) if p.pointer == PointerMode::Default && matches!(p.inner, Type::CxxVector(_)))
    }

    pub(crate) fn leaf(&self) -> &Self {
        let mut ty = self;
        while let Some(t) = ty.native_constructor() {
            ty = &t.inner;
        }
        ty
    }

    pub(crate) fn is_atom(&self) -> bool {
        matches!(self, Type::Ident(ident) if crate::syntax::Atom::from(&ident.rust).is_some())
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
                if ty.inner.is_native_container()
                    || matches!(&ty.inner, Type::Ident(id) if types.instance(&id.rust).is_some())
                {
                    Some(ImplKey::VectorRead(key))
                } else {
                    Some(ImplKey::CxxVector(key))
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
        let symbol = if inner.is_native_container() && !matches!(outer, Type::UniquePtr(_)) {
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
