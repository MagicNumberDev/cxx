// Named template declarations and named instances of them:
//
//     #[cxx_template]
//     type Handle<T>;
//
//     #[cxx_instance(Handle<Node>)]
//     type NodeHandle;
//
// A template declaration does not introduce a type. It only records how many
// type parameters the C++ class template takes, so that instances can be
// checked. An instance declaration introduces an opaque C++ type whose native
// spelling is the template expression, while `NodeHandle` remains a local Rust
// name for it.

use crate::syntax::atom::Atom;
use crate::syntax::mangle;
use crate::syntax::map::{Entry, UnorderedMap};
use crate::syntax::report::Errors;
use crate::syntax::resolve::Resolution;
use crate::syntax::set::UnorderedSet;
use crate::syntax::{Api, ExternType, Pair, Symbol};
use proc_macro2::Ident;
use syn::parse::{Parse, ParseStream, Result};
use syn::{Error, Meta, Token};

// Limits on how deeply instances may be nested, so that a bridge cannot make
// the compiler recurse without bound while expanding an identity.
const MAX_INSTANCE_DEPTH: u32 = 16;
// A shallow graph can still expand exponentially, e.g. Pair<Prev, Prev>.
// Count each occurrence in the expanded type, not just distinct declarations.
const MAX_INSTANCE_NODES: usize = 4096;

// `Err(())` after the error has already been reported.
type Resolved<T> = std::result::Result<T, ()>;

/// `#[cxx_template] type Handle<T, U>;`
pub(crate) struct Template {
    /// Type parameters in declaration order. Only how many there are is
    /// significant; the substitution is performed by the C++ compiler.
    pub params: Vec<Ident>,
}

/// `Handle<Node, Other>` as written inside `#[cxx_instance(...)]`.
pub(crate) struct TemplateInstance {
    pub template: Ident,
    pub args: Vec<TemplateArg>,
}

pub(crate) enum TemplateArg {
    /// `Node`: the name of a C++ type or of another instance declared in the
    /// same bridge.
    Named(Ident),
    /// `Other<Node>`
    Instance(Box<TemplateInstance>),
}

/// A template instance after all of its arguments have been resolved.
pub(crate) struct Instance<'a> {
    /// Namespace and C++ name of the template.
    pub template: &'a Pair,
    pub args: Vec<InstanceArg<'a>>,
    depth: u32,
    nodes: usize,
    /// Identity of this instance, shared by the link symbols of the generic
    /// instantiations pertaining to it. See `mangle::instance`.
    pub symbol: Symbol,
}

pub(crate) enum InstanceArg<'a> {
    /// A C++ type that is not a template instance.
    Type(&'a Pair),
    /// Another instance, by index into the list of all resolved instances.
    Instance(usize),
}

impl Template {
    pub(crate) fn parse_attribute(meta: &Meta) -> Result<()> {
        let error_span = match meta {
            Meta::Path(_) => return Ok(()),
            Meta::List(meta) => meta.delimiter.span().open(),
            Meta::NameValue(meta) => meta.eq_token.span,
        };
        Err(Error::new(
            error_span,
            "#[cxx_template] attribute does not accept an argument",
        ))
    }
}

impl TemplateInstance {
    pub(crate) fn parse_attribute(meta: &Meta) -> Result<Self> {
        match meta {
            Meta::List(meta) => meta.parse_args::<Self>(),
            _ => Err(Error::new_spanned(
                meta,
                "expected a template instance, like #[cxx_instance(Handle<Node>)]",
            )),
        }
    }
}

impl Parse for TemplateInstance {
    fn parse(input: ParseStream) -> Result<Self> {
        let template: Ident = input.parse()?;
        if !input.peek(Token![<]) {
            return Err(input.error("expected template arguments, like `Handle<Node>`"));
        }
        let args = parse_args(input, 1)?;
        Ok(TemplateInstance { template, args })
    }
}

// Parses `<Arg, Arg, ...>` up to and including its closing `>`. Unlike a
// delimited group, this leaves the enclosing stream to continue afterwards, so
// the arguments are read one at a time.
fn parse_args(input: ParseStream, depth: u32) -> Result<Vec<TemplateArg>> {
    if depth > MAX_INSTANCE_DEPTH {
        return Err(input.error("template instance is nested too deeply"));
    }
    input.parse::<Token![<]>()?;
    let mut args = Vec::new();
    while !input.peek(Token![>]) {
        let name: Ident = input.parse()?;
        args.push(if input.peek(Token![<]) {
            TemplateArg::Instance(Box::new(TemplateInstance {
                template: name,
                args: parse_args(input, depth + 1)?,
            }))
        } else {
            TemplateArg::Named(name)
        });
        if !input.peek(Token![>]) {
            input.parse::<Token![,]>()?;
        }
    }
    input.parse::<Token![>]>()?;
    Ok(args)
}

impl Instance<'_> {
    /// The instance as a fully qualified C++ type-id, for example
    /// `::demo::Handle< ::demo::Node>`.
    pub(crate) fn to_fully_qualified(&self, instances: &[Instance]) -> String {
        let mut out = String::new();
        self.write_fully_qualified(&mut out, instances);
        out
    }

    fn write_fully_qualified(&self, out: &mut String, instances: &[Instance]) {
        out.push_str(&self.template.to_fully_qualified());
        out.push('<');
        for (i, arg) in self.args.iter().enumerate() {
            // Every argument starts with `::`. The space keeps `<::` from
            // being read as a digraph.
            out.push_str(if i > 0 { ", " } else { " " });
            match arg {
                InstanceArg::Type(pair) => out.push_str(&pair.to_fully_qualified()),
                InstanceArg::Instance(index) => {
                    instances[*index].write_fully_qualified(out, instances);
                }
            }
        }
        out.push('>');
    }
}

/// Resolves every `#[cxx_instance(...)]` declaration to the instance it names.
///
/// Returns the resolved instances, and for each one that is named by a
/// declaration the index at which it was placed. A declaration that fails to
/// resolve is reported and left out; its type then behaves as an ordinary
/// opaque C++ type up to the point where the errors are propagated.
pub(crate) fn resolve_instances<'a>(
    cx: &mut Errors,
    apis: &'a [Api],
    templates: &UnorderedMap<&'a Ident, &'a ExternType>,
    resolutions: &UnorderedMap<&'a Ident, Resolution<'a>>,
    rust: &UnorderedSet<&'a Ident>,
) -> (Vec<Instance<'a>>, UnorderedMap<&'a Ident, usize>) {
    let decls: Vec<Declaration<'a>> = apis
        .iter()
        .filter_map(|api| match api {
            Api::CxxType(ety) if ety.template.is_none() => {
                ety.instance.as_ref().map(|instance| Declaration {
                    name: &ety.name.rust,
                    instance,
                    introduces: true,
                })
            }
            Api::TypeAlias(alias) => alias.instance.as_ref().map(|instance| Declaration {
                name: &alias.name.rust,
                instance,
                introduces: false,
            }),
            _ => None,
        })
        .collect();

    let mut resolver = Resolver {
        cx,
        templates,
        resolutions,
        rust,
        decls: UnorderedMap::new(),
        instances: Vec::new(),
        index: UnorderedMap::new(),
        names: UnorderedMap::new(),
        resolving: UnorderedMap::new(),
    };
    // Visiting the declarations in source order keeps the diagnostics, and the
    // numbering of the instances, independent of hash iteration order.
    for decl in &decls {
        resolver.decls.insert(decl.name, *decl);
    }
    for decl in &decls {
        resolver.declare(decl.name, 1);
    }

    (resolver.instances, resolver.index)
}

#[derive(Clone, Copy)]
struct Declaration<'a> {
    name: &'a Ident,
    instance: &'a TemplateInstance,
    /// Whether the declaration introduces a new Rust type, as opposed to
    /// giving a local name to one introduced elsewhere.
    introduces: bool,
}

struct Resolver<'a, 'cx> {
    cx: &'cx mut Errors,
    templates: &'cx UnorderedMap<&'a Ident, &'a ExternType>,
    resolutions: &'cx UnorderedMap<&'a Ident, Resolution<'a>>,
    rust: &'cx UnorderedSet<&'a Ident>,
    /// Instance declarations by the Rust name they give to an instance.
    decls: UnorderedMap<&'a Ident, Declaration<'a>>,
    instances: Vec<Instance<'a>>,
    index: UnorderedMap<&'a Ident, usize>,
    /// The name given to each identity by a declaration that introduces a Rust
    /// type, to reject introducing the same instance twice.
    names: UnorderedMap<Symbol, &'a Ident>,
    /// Names whose declaration is currently being resolved, to detect cycles.
    resolving: UnorderedMap<&'a Ident, ()>,
}

impl<'a, 'cx> Resolver<'a, 'cx> {
    /// Resolves the instance declared under `name`, unless that has happened
    /// already, and returns its index.
    fn declare(&mut self, name: &'a Ident, depth: u32) -> Option<usize> {
        if let Some(&index) = self.index.get(name) {
            return Some(index);
        }
        if self.resolving.insert(name, ()).is_some() {
            return None; // Reported where the cycle is detected.
        }
        let decl = self.decls[name];
        let instance = self.instance(decl.instance, depth);
        self.resolving.remove(name);
        let Ok(instance) = instance else {
            return None;
        };
        // Two declarations that both introduce a Rust type cannot name the
        // same instance: they would be two Rust types behind a single set of
        // C++ symbols. An alias only refers to a type introduced elsewhere, so
        // it is free to name an instance again.
        if decl.introduces {
            match self.names.entry(instance.symbol.clone()) {
                Entry::Occupied(entry) => {
                    let msg = format!(
                        "the instance `{}` is already named `{}`",
                        instance.to_fully_qualified(&self.instances),
                        entry.get(),
                    );
                    self.cx.error(name, msg);
                    return None;
                }
                Entry::Vacant(entry) => {
                    entry.insert(name);
                }
            }
        }
        let index = self.instances.len();
        self.index.insert(name, index);
        self.instances.push(instance);
        Some(index)
    }

    fn instance(&mut self, ast: &'a TemplateInstance, depth: u32) -> Resolved<Instance<'a>> {
        if depth > MAX_INSTANCE_DEPTH {
            self.cx
                .error(&ast.template, "template instance is nested too deeply");
            return Err(());
        }

        let Some(decl) = self.templates.get(&ast.template) else {
            let msg = format!(
                "`{}` is not declared as a template; expected a `#[cxx_template] type {}<...>;` declaration",
                ast.template, ast.template,
            );
            self.cx.error(&ast.template, msg);
            return Err(());
        };

        let params = decl.template.as_ref().unwrap().params.len();
        if ast.args.len() != params {
            let msg = match params {
                0 => format!("template `{}` takes no type arguments", ast.template),
                1 => format!(
                    "template `{}` takes 1 type argument but {} were supplied",
                    ast.template,
                    ast.args.len(),
                ),
                _ => format!(
                    "template `{}` takes {} type arguments but {} were supplied",
                    ast.template,
                    params,
                    ast.args.len(),
                ),
            };
            self.cx.error(&ast.template, msg);
            return Err(());
        }

        // The recursion guard above bounds forward references. A previously
        // resolved child costs no recursion, but still contributes its full
        // height and size to the type we are about to mangle.
        let mut height = 1;
        let mut nodes = 1;
        let mut args = Vec::with_capacity(ast.args.len());
        for arg in &ast.args {
            let arg = self.argument(arg, depth)?;
            match &arg {
                InstanceArg::Type(_) => nodes += 1,
                InstanceArg::Instance(index) => {
                    let child = &self.instances[*index];
                    height = height.max(1 + child.depth);
                    nodes += child.nodes;
                }
            }
            if height > MAX_INSTANCE_DEPTH {
                self.cx
                    .error(&ast.template, "template instance is nested too deeply");
                return Err(());
            }
            if nodes > MAX_INSTANCE_NODES {
                self.cx
                    .error(&ast.template, "expanded template instance is too large");
                return Err(());
            }
            args.push(arg);
        }

        Ok(Instance {
            template: &decl.name,
            symbol: mangle::instance(&decl.name, &args, &self.instances),
            depth: height,
            nodes,
            args,
        })
    }

    fn argument(&mut self, arg: &'a TemplateArg, depth: u32) -> Resolved<InstanceArg<'a>> {
        match arg {
            TemplateArg::Instance(ast) => {
                let instance = self.instance(ast, depth + 1)?;
                let index = self.instances.len();
                self.instances.push(instance);
                Ok(InstanceArg::Instance(index))
            }
            TemplateArg::Named(ident) => {
                if self.decls.contains_key(ident) {
                    if self.resolving.contains_key(ident) {
                        let msg = format!(
                            "cyclic template instance declarations involving `{}`",
                            ident
                        );
                        self.cx.error(ident, msg);
                        return Err(());
                    }
                    return match self.declare(ident, depth + 1) {
                        Some(index) => Ok(InstanceArg::Instance(index)),
                        None => Err(()),
                    };
                }
                if self.templates.contains_key(ident) {
                    let msg = format!(
                        "`{}` is a template rather than a type; name an instance of it with #[cxx_instance({}<...>)]",
                        ident, ident,
                    );
                    self.cx.error(ident, msg);
                    return Err(());
                }
                if self.rust.contains(ident) {
                    let msg = format!(
                        "Rust type `{}` cannot be used as a template argument; only C++ types can",
                        ident,
                    );
                    self.cx.error(ident, msg);
                    return Err(());
                }
                if Atom::from(ident).is_some() {
                    let msg = format!(
                        "primitive type `{}` is not supported as a template argument yet",
                        ident,
                    );
                    self.cx.error(ident, msg);
                    return Err(());
                }
                match self.resolutions.get(ident) {
                    Some(resolution) => Ok(InstanceArg::Type(resolution.name)),
                    None => {
                        let msg = format!("unsupported type: {}", ident);
                        self.cx.error(ident, msg);
                        Err(())
                    }
                }
            }
        }
    }
}
