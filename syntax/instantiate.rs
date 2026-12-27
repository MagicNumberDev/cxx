use crate::syntax::native_type::NativeType;
use crate::syntax::resolve::TypeNames;
use crate::syntax::types::Types;
use crate::syntax::{Symbol, Ty1, Type, mangle};
use proc_macro2::Span;
use std::hash::{Hash, Hasher};

#[derive(PartialEq, Eq, Hash)]
pub(crate) enum ImplKey<'a> {
    RustBox(NamedImplKey<'a>),
    RustVec(NamedImplKey<'a>),
    UniquePtr(NamedImplKey<'a>),
    SharedPtr(NamedImplKey<'a>),
    WeakPtr(NamedImplKey<'a>),
    VectorRead(NamedImplKey<'a>),
    CxxVector(NamedImplKey<'a>),
    OwnedOptional(NamedImplKey<'a>),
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
        if matches!(self, ImplKey::VectorRead(_) | ImplKey::CxxOptional(_))
            && inner.native_constructor().is_some()
        {
            let leaf = inner.leaf();
            return types.is_local(leaf) || leaf.is_atom();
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
            | ImplKey::VectorRead(key)
            | ImplKey::CxxVector(key)
            | ImplKey::OwnedOptional(key)
            | ImplKey::CxxOptional(key) => key,
        }
    }
}

#[derive(Clone)]
pub(crate) struct NamedImplKey<'a> {
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub begin_span: Span,
    /// Mangled form of the `inner` type.
    pub symbol: Symbol,
    identity: NativeType,
    /// Generic type - e.g. `UniquePtr<u8>`.
    pub outer: &'a Type,
    /// Generic type argument - e.g. `u8` from `UniquePtr<u8>`.
    pub inner: &'a Type,
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub end_span: Span,
}

impl Ty1 {
    // Standard-only expressions have no downstream local leaf. Give each
    // operation a local, zero-sized Rust witness. The length-prefixed path
    // records constructor boundaries and contains no Rust aliases. This name
    // is only used for re-exporting a witness, never for linkage or equality.
    #[cfg_attr(not(proc_macro), allow(dead_code))]
    pub(crate) fn standard_marker(&self) -> proc_macro2::Ident {
        use std::fmt::Write;
        let mut name = String::from("cxxbridgeOps");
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
        matches!(self, Type::UniquePtr(p) if matches!(&p.inner, Type::CxxVector(v) if matches!(v.inner, Type::Ident(_))))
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
        match self {
            Type::RustBox(ty) => Some(ImplKey::RustBox(NamedImplKey::new(self, ty, types)?)),
            Type::RustVec(ty) => Some(ImplKey::RustVec(NamedImplKey::new(self, ty, types)?)),
            Type::UniquePtr(ty) => match &ty.inner {
                // Keep destruction independent of borrowed element operations.
                Type::CxxOptional(opt) => Some(ImplKey::OwnedOptional(NamedImplKey::new(
                    &ty.inner, opt, types,
                )?)),
                _ => Some(ImplKey::UniquePtr(NamedImplKey::new(self, ty, types)?)),
            },
            Type::SharedPtr(ty) => Some(ImplKey::SharedPtr(NamedImplKey::new(self, ty, types)?)),
            Type::WeakPtr(ty) => Some(ImplKey::WeakPtr(NamedImplKey::new(self, ty, types)?)),
            Type::CxxVector(ty) => {
                let key = NamedImplKey::new(self, ty, types)?;
                if ty.inner.native_constructor().is_some()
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
        Some(NamedImplKey {
            identity: NativeType::resolve(inner, types)?,
            symbol: if inner.native_constructor().is_some() && !matches!(outer, Type::UniquePtr(_))
            {
                mangle::instance(&NativeType::resolve(inner, types)?)
            } else {
                mangle::typename(inner, types)?
            },
            begin_span: ty1.name.span(),
            outer,
            inner,
            end_span: ty1.rangle.span,
        })
    }
}
