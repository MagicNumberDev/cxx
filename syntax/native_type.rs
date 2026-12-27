//! Closed C++ type expressions shared by the two generators. Source spans,
//! Rust aliases, ownership and available operations are deliberately separate.

use crate::syntax::application::Constructor;
use crate::syntax::atom::Atom::{self, *};
use crate::syntax::atom::CharKind;
use crate::syntax::resolve::TypeNames;
use crate::syntax::{Pair, Ty1, Type};
use proc_macro2::Ident;
use std::fmt::Write;

pub(crate) const MAX_DEPTH: u32 = 16;
pub(crate) const MAX_NODES: usize = 4096;

/// An outer lvalue qualifier. The borrow lifetime belongs to the Rust
/// declaration and is never part of C++ linkage identity.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) struct Lvalue {
    pub mutable: bool,
}

/// A qualified name with ordered type arguments and an optional trailing
/// array extent. An extent is never interpreted as a type name.
#[derive(Clone, Eq, Hash, PartialEq)]
pub(crate) struct NativeType {
    pub reference: Option<Lvalue>,
    pub name: Vec<String>,
    pub args: Vec<NativeType>,
    pub extent: Option<usize>,
    pub depth: u32,
    pub nodes: usize,
}

impl NativeType {
    pub fn named(pair: &Pair) -> Self {
        let name = pair
            .namespace
            .iter()
            .map(ToString::to_string)
            .chain([pair.cxx.to_string()])
            .collect();
        Self {
            name,
            reference: None,
            args: Vec::new(),
            extent: None,
            depth: 0,
            nodes: 1,
        }
    }

    fn builtin(path: &str) -> Self {
        Self {
            name: path.split("::").map(str::to_owned).collect(),
            reference: None,
            args: Vec::new(),
            extent: None,
            depth: 0,
            nodes: 1,
        }
    }

    pub fn atom(atom: Atom) -> Self {
        Self::builtin(atom.cpp().trim_start_matches("::"))
    }

    pub fn constructor(name: &Ident) -> Option<Self> {
        let path = Constructor::from_name(name)?.native_cpp()?;
        Some(Self::builtin(path.trim_start_matches("::")))
    }

    pub fn push(&mut self, child: Self) -> Result<(), &'static str> {
        self.depth = self.depth.max(child.depth + 1);
        self.nodes += child.nodes;
        if self.depth > MAX_DEPTH {
            return Err("template instance is nested too deeply");
        }
        if self.nodes > MAX_NODES {
            return Err("expanded template instance is too large");
        }
        self.args.push(child);
        Ok(())
    }

    pub fn resolve(ty: &Type, types: &TypeNames) -> Option<Self> {
        match ty {
            Type::Ident(ident) => {
                let id = &ident.rust;
                if let Some(atom) = Atom::from(id) {
                    Some(Self::atom(atom))
                } else if let Some(instance) = types.instance(id) {
                    Some(instance.clone())
                } else {
                    Some(Self::named(types.resolutions.get(id)?.name))
                }
            }
            Type::Apply(a) => Self::ordered(a, types)?.ok(),
            Type::Void(_) => Some(Self::builtin("rust::Unit")),
            Type::NativeRef(r) => {
                let mut target = Self::resolve(&r.inner, types)?;
                if target.reference.is_some() {
                    return None;
                }
                target.reference = Some(Lvalue {
                    mutable: r.mutable(),
                });
                if r.optional {
                    let mut node = Self::builtin("std::optional");
                    node.push(target).ok()?;
                    return Some(node);
                }
                Some(target)
            }
            Type::RustBox(t) | Type::RustVec(t) => {
                let mut node = Self::builtin(if matches!(ty, Type::RustBox(_)) {
                    "rust::Box"
                } else {
                    "rust::Vec"
                });
                node.push(Self::resolve(&t.inner, types)?).ok()?;
                Some(node)
            }
            _ => Self::application(ty.native_constructor()?, types)?.ok(),
        }
    }

    pub fn ordered(
        a: &crate::syntax::application::Application,
        types: &TypeNames,
    ) -> Option<Result<Self, &'static str>> {
        let mut node = Self::builtin(a.kind.cpp().trim_start_matches("::"));
        node.extent = a.extent;
        for arg in &a.args {
            if let Err(err) = node.push(Self::resolve(arg, types)?) {
                return Some(Err(err));
            }
        }
        Some(Ok(node))
    }

    pub fn application(t: &Ty1, types: &TypeNames) -> Option<Result<Self, &'static str>> {
        let mut node = Self::constructor(&t.name)?;
        let child = Self::resolve(&t.inner, types)?;
        Some(node.push(child).map(|()| node))
    }

    pub fn to_fully_qualified(&self) -> String {
        let mut out = String::new();
        self.write_cpp(&mut out);
        out
    }

    fn write_cpp(&self, out: &mut String) {
        if self.name.len() == 1
            && (matches!(self.name[0].as_str(), "bool" | "float" | "double")
                || CharKind::from_cpp(&self.name[0]).is_some())
        {
            out.push_str(&self.name[0]);
        } else {
            for segment in &self.name {
                write!(out, "::{segment}").unwrap();
            }
        }
        if !self.args.is_empty() {
            out.push_str("< ");
            for (i, arg) in self.args.iter().enumerate() {
                if i != 0 {
                    out.push_str(", ");
                }
                arg.write_cpp(out);
            }
            if let Some(n) = self.extent {
                write!(out, ", {n}").unwrap();
            }
            out.push('>');
        }
        if let Some(reference) = self.reference {
            out.push_str(if reference.mutable { " &" } else { " const &" });
        }
    }
}

impl Type {
    pub fn rust_container(&self) -> bool {
        matches!(self, Self::Apply(a) if a.kind.rust_container())
    }

    pub fn native_application(&self) -> bool {
        matches!(self, Self::Apply(a) if a.kind.native())
    }

    pub fn is_native_container(&self) -> bool {
        self.native_constructor().is_some() || self.native_application()
    }

    pub fn native_constructor(&self) -> Option<&Ty1> {
        match self {
            Self::UniquePtr(t)
            | Self::SharedPtr(t)
            | Self::WeakPtr(t)
            | Self::CxxVector(t)
            | Self::CxxOptional(t) => Some(t),
            _ => None,
        }
    }

    pub(crate) fn constructor(&self) -> Option<Constructor> {
        if let Some(ty) = self.native_constructor() {
            return ty.constructor();
        }
        match self {
            Self::RustBox(_) => Some(Constructor::RustBox),
            Self::RustVec(_) => Some(Constructor::RustVec),
            Self::Apply(a) => Some(Constructor::Application(a.kind)),
            _ => None,
        }
    }

    pub(crate) fn is_atom(&self) -> bool {
        matches!(self, Type::Ident(ident) if Atom::from(&ident.rust).is_some())
    }
}

impl Ty1 {
    pub(crate) fn constructor(&self) -> Option<Constructor> {
        Constructor::from_name(&self.name)
    }
}

impl Atom {
    pub fn cpp(self) -> &'static str {
        match self {
            Bool => "bool",
            Char(kind) => kind.cpp(),
            U8 => "::std::uint8_t",
            U16 => "::std::uint16_t",
            U32 => "::std::uint32_t",
            U64 => "::std::uint64_t",
            Usize => "::std::size_t",
            I8 => "::std::int8_t",
            I16 => "::std::int16_t",
            I32 => "::std::int32_t",
            I64 => "::std::int64_t",
            Isize => "::rust::isize",
            F32 => "float",
            F64 => "double",
            CxxString(kind) => kind.string(),
            StringView(kind) => kind.view(),
            RustString => "::rust::String",
        }
    }
}
