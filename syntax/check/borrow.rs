//! Borrow facts for bridge values. Follow declarations, not just the outer
//! constructor: moving an owner does not extend the lifetime of its fields.

use crate::syntax::atom::Atom;
use crate::syntax::set::UnorderedSet;
use crate::syntax::visit::{self, Visit};
use crate::syntax::{NamedType, Type, Types};
use proc_macro2::Ident;
use syn::{GenericArgument, Lifetime, PathArguments};

#[derive(Default)]
pub(super) struct Borrows {
    pub native: bool,
    // A function pointer is not an owning codec representation, but the
    // pointer itself carries no borrow of the enclosing function's inputs.
    callback: bool,
    // None denotes a view for which there is no usable named lifetime.
    origins: Vec<Option<Lifetime>>,
}

impl Borrows {
    pub fn of(types: &Types, ty: &Type) -> Self {
        let mut scan = Scan::new(types);
        scan.visit_type(ty);
        scan.facts
    }

    pub fn in_template_argument(types: &Types, id: &Ident) -> bool {
        let mut scan = Scan::new(types);
        scan.template_argument = true;
        scan.named(id, Vec::new());
        scan.facts.any()
    }

    pub fn any(&self) -> bool {
        self.callback || !self.origins.is_empty()
    }

    pub fn overlaps(&self, output: &Lifetime) -> bool {
        self.origins
            .iter()
            .any(|lt| output.ident == "_" || lt.as_ref().is_some_and(|lt| lt == output))
    }
}

struct Scan<'a> {
    types: &'a Types<'a>,
    facts: Borrows,
    template_argument: bool,
    bindings: Vec<(Lifetime, Option<Lifetime>)>,
    // A declaration may occur more than once with different lifetime arguments.
    visited: UnorderedSet<(Ident, Vec<Option<Lifetime>>)>,
}

impl<'a> Scan<'a> {
    fn new(types: &'a Types<'a>) -> Self {
        Self {
            types,
            facts: Borrows::default(),
            template_argument: false,
            bindings: Vec::new(),
            visited: UnorderedSet::new(),
        }
    }

    fn resolve(&self, lt: &Lifetime) -> Option<Lifetime> {
        self.bindings
            .iter()
            .find(|(param, _)| param == lt)
            .map_or_else(|| Some(lt.clone()), |(_, actual)| actual.clone())
    }

    fn record(&mut self, lt: Option<&Lifetime>) {
        self.facts.origins.push(lt.and_then(|lt| self.resolve(lt)));
    }

    fn named(&mut self, id: &Ident, args: Vec<Option<Lifetime>>) {
        let types = self.types;
        let Some(decl) = types.try_resolve(id) else {
            self.facts.origins.extend(args);
            return;
        };
        if !self.visited.insert((id.clone(), args.clone())) {
            return;
        }
        let params = &decl.generics.lifetimes;
        let bindings = params
            .iter()
            .cloned()
            .zip(args.iter().cloned().chain(std::iter::repeat(None)))
            .collect();
        let outer = std::mem::replace(&mut self.bindings, bindings);
        if let Some(shared) = types.structs.get(id) {
            for field in &shared.fields {
                self.visit_type(&field.ty);
            }
        } else {
            // Opaque definitions cannot be inspected across a crate boundary.
            // Keep their declared lifetimes even if an alias hides the RHS.
            if !params.is_empty() && args.is_empty() {
                self.record(None);
            }
            self.facts.origins.extend(args);
            if let Some(alias) = types.aliases.get(id) {
                self.alias(&alias.ty);
            }
        }
        self.bindings = outer;
    }

    fn alias(&mut self, ty: &syn::Type) {
        match ty {
            syn::Type::Path(path) => {
                if let Some(qself) = &path.qself {
                    self.alias(&qself.ty);
                }
                // Resolve only `Name` and `self::Name` in this bridge. The
                // last segment of an external path may shadow a local alias.
                let segments = &path.path.segments;
                let local = path.qself.is_none()
                    && path.path.leading_colon.is_none()
                    && (segments.len() == 1 || segments.len() == 2 && segments[0].ident == "self");
                for (index, segment) in segments.iter().enumerate() {
                    let mut args = Vec::new();
                    if segment.ident == "CxxRef" || segment.ident == "CxxMut" {
                        self.facts.native = true;
                        self.record(None);
                    } else if matches!(Atom::from(&segment.ident), Some(Atom::StringView(_))) {
                        self.record(None);
                    }
                    if let PathArguments::AngleBracketed(generic) = &segment.arguments {
                        for arg in &generic.args {
                            match arg {
                                GenericArgument::Lifetime(lt) => args.push(self.resolve(lt)),
                                GenericArgument::Type(inner) => self.alias(inner),
                                // A const argument carries no lifetime in a native
                                // specialization. Keep ABI ownership checks conservative.
                                GenericArgument::Const(_) if self.template_argument => {}
                                _ => self.record(None),
                            }
                        }
                    }
                    if matches!(segment.arguments, PathArguments::Parenthesized(_)) {
                        self.record(None);
                    }
                    if local && index + 1 == segments.len() {
                        self.named(&segment.ident, args);
                    } else {
                        self.facts.origins.extend(args);
                    }
                }
            }
            syn::Type::Reference(r) => {
                self.record(r.lifetime.as_ref());
                self.alias(&r.elem);
            }
            syn::Type::Tuple(tuple) => {
                for elem in &tuple.elems {
                    self.alias(elem);
                }
            }
            syn::Type::Array(array) => self.alias(&array.elem),
            syn::Type::Slice(slice) => self.alias(&slice.elem),
            syn::Type::Paren(paren) => self.alias(&paren.elem),
            syn::Type::Group(group) => self.alias(&group.elem),
            // Raw pointers, function pointers and unrecognized syntax do not
            // establish an owned representation.
            _ => self.record(None),
        }
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_type(&mut self, ty: &'a Type) {
        match ty {
            Type::Ident(NamedType { rust, generics }) => {
                let args = generics
                    .lifetimes
                    .iter()
                    .map(|lt| self.resolve(lt))
                    .collect();
                self.named(rust, args);
                if ty.string_view().is_some() && generics.lifetimes.is_empty() {
                    self.record(None);
                }
            }
            Type::NativeRef(r) => {
                self.facts.native = true;
                self.record(Some(&r.lifetime));
            }
            Type::Ref(r) | Type::Str(r) => self.record(r.lifetime.as_ref()),
            Type::Span(s) | Type::SliceRef(s) => self.record(s.lifetime.as_ref()),
            Type::Fn(_) => self.facts.callback = true,
            Type::Ptr(_) => self.record(None),
            _ => {}
        }
        visit::visit_type(self, ty);
    }
}
