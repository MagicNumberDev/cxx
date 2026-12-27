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
use crate::syntax::map::{Entry, UnorderedMap};
use crate::syntax::native_type::{MAX_DEPTH, NativeType};
use crate::syntax::report::Errors;
use crate::syntax::resolve::Resolution;
use crate::syntax::set::UnorderedSet;
use crate::syntax::{Api, ExternType};
use proc_macro2::Ident;
use syn::parse::{Parse, ParseStream, Result};
use syn::{Error, Meta, Token};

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
    Extent(syn::LitInt),
    /// `Other<Node>`
    Instance(Box<TemplateInstance>),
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

pub(crate) fn extent(lit: &syn::LitInt) -> Result<usize> {
    if !matches!(lit.suffix(), "" | "usize") {
        return Err(Error::new_spanned(
            lit,
            "array extent must be a usize literal",
        ));
    }
    lit.base10_parse()
}

// Parses `<Arg, Arg, ...>` up to and including its closing `>`. Unlike a
// delimited group, this leaves the enclosing stream to continue afterwards, so
// the arguments are read one at a time.
fn parse_args(input: ParseStream, depth: u32) -> Result<Vec<TemplateArg>> {
    if depth > MAX_DEPTH {
        return Err(input.error("template instance is nested too deeply"));
    }
    input.parse::<Token![<]>()?;
    let mut args = Vec::new();
    while !input.peek(Token![>]) {
        if input.peek(syn::LitInt) {
            args.push(TemplateArg::Extent(input.parse()?));
        } else {
            let name: Ident = input.parse()?;
            args.push(if input.peek(Token![<]) {
                TemplateArg::Instance(Box::new(TemplateInstance {
                    template: name,
                    args: parse_args(input, depth + 1)?,
                }))
            } else {
                TemplateArg::Named(name)
            });
        }
        if !input.peek(Token![>]) {
            input.parse::<Token![,]>()?;
        }
    }
    input.parse::<Token![>]>()?;
    Ok(args)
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
) -> (Vec<NativeType>, UnorderedMap<&'a Ident, usize>) {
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
    instances: Vec<NativeType>,
    index: UnorderedMap<&'a Ident, usize>,
    /// The name given to each identity by a declaration that introduces a Rust
    /// type, to reject introducing the same instance twice.
    names: UnorderedMap<NativeType, &'a Ident>,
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
            match self.names.entry(instance.clone()) {
                Entry::Occupied(entry) => {
                    let msg = format!(
                        "the instance `{}` is already named `{}`",
                        instance.to_fully_qualified(),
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

    fn instance(&mut self, ast: &'a TemplateInstance, depth: u32) -> Resolved<NativeType> {
        if depth > MAX_DEPTH {
            self.cx
                .error(&ast.template, "template instance is nested too deeply");
            return Err(());
        }

        let (mut node, params) = if let Some(decl) = self.templates.get(&ast.template) {
            (
                NativeType::named(&decl.name),
                decl.template.as_ref().unwrap().params.len(),
            )
        } else if depth > 1
            && let Some(node) = NativeType::constructor(&ast.template)
        {
            let arity = crate::syntax::application::Kind::parse(&ast.template, ast.args.len())
                .map_or(1, |(_, arity)| arity);
            (node, arity)
        } else {
            let msg = format!(
                "`{}` is not declared as a template; expected a `#[cxx_template] type {}<...>;` declaration",
                ast.template, ast.template,
            );
            self.cx.error(&ast.template, msg);
            return Err(());
        };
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
        for (i, arg) in ast.args.iter().enumerate() {
            if node.name == ["std", "array"] && i == 1 {
                let TemplateArg::Extent(n) = arg else {
                    self.cx
                        .error(&ast.template, "expected a literal array extent");
                    return Err(());
                };
                node.extent = Some(extent(n).map_err(|err| self.cx.push(err))?);
                continue;
            }
            let child = self.argument(arg, depth)?;
            node.push(child)
                .map_err(|msg| self.cx.error(&ast.template, msg))?;
        }
        // The default traits and allocator are implicit in the STL aliases.
        if node.name == ["std", "basic_string"]
            && let [unit] = node.args.as_slice()
        {
            if let [name] = unit.name.as_slice()
                && unit.args.is_empty()
                && let Some(kind) = crate::syntax::atom::CharKind::from_cpp(name)
            {
                return Ok(NativeType::atom(Atom::CxxString(kind)));
            }
            if ast.template == "CxxBasicString" {
                self.cx.error(
                    &ast.template,
                    "expected CxxBasicString<C> with a native character type",
                );
                return Err(());
            }
        }
        Ok(node)
    }

    fn argument(&mut self, arg: &'a TemplateArg, depth: u32) -> Resolved<NativeType> {
        match arg {
            TemplateArg::Extent(n) => {
                self.cx
                    .error(n, "integer arguments require an array extent");
                Err(())
            }
            TemplateArg::Instance(ast) => self.instance(ast, depth + 1),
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
                        Some(index) => Ok(self.instances[index].clone()),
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
                if let Some(atom) = Atom::from(ident) {
                    if matches!(atom, Atom::StringView(_)) {
                        self.cx.error(
                            ident,
                            "template arguments cannot erase string view lifetimes",
                        );
                        return Err(());
                    }
                    if atom == Atom::RustString {
                        self.cx.error(
                            ident,
                            "Rust String cannot be used as a native template argument",
                        );
                        return Err(());
                    }
                    return Ok(NativeType::atom(atom));
                }
                match self.resolutions.get(ident) {
                    Some(resolution) if !resolution.generics.lifetimes.is_empty() => {
                        self.cx
                            .error(ident, "template arguments cannot erase lifetime parameters");
                        Err(())
                    }
                    Some(resolution) => Ok(NativeType::named(resolution.name)),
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
