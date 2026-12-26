use crate::syntax::attrs::OtherAttrs;
use crate::syntax::map::UnorderedMap;
use crate::syntax::template::Instance;
use crate::syntax::{Lifetimes, NamedType, Pair, Types};
use proc_macro2::Ident;

#[derive(Copy, Clone)]
pub(crate) struct Resolution<'a> {
    pub name: &'a Pair,
    #[cfg_attr(not(proc_macro), expect(dead_code))]
    pub attrs: &'a OtherAttrs,
    pub generics: &'a Lifetimes,
}

/// The tables by which a type written in a bridge is identified, used while
/// `Types` is still being collected.
pub(crate) struct TypeNames<'a> {
    pub resolutions: &'a UnorderedMap<&'a Ident, Resolution<'a>>,
    /// See `Types::instances`.
    pub instances: &'a [Instance<'a>],
    /// See `Types::instance_index`.
    pub instance_index: &'a UnorderedMap<&'a Ident, usize>,
}

impl<'a> TypeNames<'a> {
    /// The template instance declared under the given Rust name, if any.
    pub(crate) fn instance(&self, ident: &Ident) -> Option<&'a Instance<'a>> {
        self.instance_index
            .get(ident)
            .map(|&index| &self.instances[index])
    }
}

impl<'a> Types<'a> {
    pub(crate) fn type_names(&self) -> TypeNames<'_> {
        TypeNames {
            resolutions: &self.resolutions,
            instances: &self.instances,
            instance_index: &self.instance_index,
        }
    }

    /// The instance declared under the given Rust name, as a fully qualified
    /// C++ type-id such as `::demo::Handle< ::demo::Node>`.
    pub(crate) fn instance_to_fully_qualified(&self, ident: &Ident) -> Option<String> {
        self.instance_index
            .get(ident)
            .map(|&index| self.instances[index].to_fully_qualified(&self.instances))
    }

    pub(crate) fn resolve(&self, ident: &impl UnresolvedName) -> Resolution<'a> {
        let ident = ident.ident();
        match self.try_resolve(ident) {
            Some(resolution) => resolution,
            None => panic!("Unable to resolve type `{}`", ident),
        }
    }

    pub(crate) fn try_resolve(&self, ident: &impl UnresolvedName) -> Option<Resolution<'a>> {
        let ident = ident.ident();
        self.resolutions.get(ident).copied()
    }
}

pub(crate) trait UnresolvedName {
    fn ident(&self) -> &Ident;
}

impl UnresolvedName for Ident {
    fn ident(&self) -> &Ident {
        self
    }
}

impl UnresolvedName for NamedType {
    fn ident(&self) -> &Ident {
        &self.rust
    }
}
