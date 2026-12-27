// Mangled symbol arrangements:
//
//   (a) One-off internal symbol.
//          pattern:  {CXXBRIDGE} $ {NAME}
//          examples:
//             - cxxbridge1$exception
//          defining characteristics:
//             - 2 segments, none an integer
//
//   (b) Behavior on a builtin binding without generic parameter.
//          pattern:  {CXXBRIDGE} $ {TYPE} $ {NAME}
//          examples:
//             - cxxbridge1$string$len
//          defining characteristics:
//             - 3 segments, none an integer
//
//   (c) Behavior on a builtin binding with generic parameter.
//          pattern:  {CXXBRIDGE} $ {TYPE} $ {PARAM...} $ {NAME}
//          examples:
//             - cxxbridge1$box$org$rust$Struct$alloc
//             - cxxbridge1$unique_ptr$std$vector$u8$drop
//          defining characteristics:
//             - 4+ segments, none an integer
//
//   (d) User-defined extern function.
//          pattern:  {NAMESPACE...} $ {CXXBRIDGE} $ {CXXVERSION} $ {NAME}
//          examples:
//             - cxxbridge1$189$new_client
//             - org$rust$cxxbridge1$189$new_client
//          defining characteristics:
//             - second segment from end is an integer
//
//   (e) User-defined extern member function.
//          pattern:  {NAMESPACE...} $ {CXXBRIDGE} $ {CXXVERSION} $ {TYPE} $ {NAME}
//          examples:
//             - org$cxxbridge1$189$Struct$get
//          defining characteristics:
//             - third segment from end is an integer
//
//   (f) Operator overload.
//          pattern:  {NAMESPACE...} $ {CXXBRIDGE} $ {CXXVERSION} $ {TYPE} $ operator $ {NAME}
//          examples:
//             - org$rust$cxxbridge1$189$Struct$operator$eq
//          defining characteristics:
//             - second segment from end is `operator` (not possible in type or namespace names)
//
//   (g) Closure trampoline.
//          pattern:  {NAMESPACE...} $ {CXXBRIDGE} $ {CXXVERSION} $ {TYPE?} $ {NAME} $ {ARGUMENT} $ {DIRECTION}
//          examples:
//             - org$rust$cxxbridge1$Struct$invoke$f$0
//          defining characteristics:
//             - last symbol is `0` (C half) or `1` (Rust half) which are not legal identifiers on their own
//
//   (h) Named instance of a template.
//          pattern:  {CXXBRIDGE} $ {EXTENSIONS_PROTOCOL} $ {EXTENSIONS_VERSION} $ {NAMESPACE...} $ {TEMPLATE} $ {ARGUMENT...}
//          examples:
//             - cxxbridge1$ext$1$demo$Handle$cxxbridge1$n$2$demo$Node
//             - cxxbridge1$ext$1$a$Pair$cxxbridge1$t$7$demo$Handle$cxxbridge1$n$2$demo$Node$cxxbridge1$n$1$a$Node
//          defining characteristics:
//             - begins with the extension protocol version, so extension-only symbols cannot
//               collide with upstream symbols or with another protocol version; every argument
//               after the template's own name is a fragment carrying a category and a segment count
//
//
// Mangled preprocessor variable arrangements:
//
//   (A) One-off internal variable.
//          pattern:  {CXXBRIDGE} _ {NAME}
//          examples:
//             - CXXBRIDGE1_PANIC
//             - CXXBRIDGE1_RUST_STRING
//          defining characteristics:
//             - NAME does not begin with STRUCT or ENUM
//
//   (B) Guard around user-defined type.
//          pattern:  {CXXBRIDGE} _ {STRUCT or ENUM} _ {NAMESPACE...} $ {TYPE}
//          examples:
//             - CXXBRIDGE1_STRUCT_org$rust$Struct
//             - CXXBRIDGE1_ENUM_Enabled

use crate::syntax::resolve::TypeNames;
use crate::syntax::symbol::{self, Segment, Symbol};
use crate::syntax::template::{Instance, InstanceArg};
use crate::syntax::{ExternFn, Pair, Type, Types};

const CXXBRIDGE: &str = "cxxbridge1";
const CXXVERSION: &str = env!("CARGO_PKG_VERSION_PATCH");
const EXTENSIONS_PROTOCOL: &str = "ext";
const EXTENSIONS_VERSION: &str = "1";

macro_rules! join {
    ($($segment:expr),+ $(,)?) => {
        symbol::join(&[$(&$segment),+])
    };
}

pub(crate) fn extern_fn(efn: &ExternFn, types: &Types) -> Symbol {
    match efn.self_type() {
        Some(self_type) => {
            let self_type_ident = types.resolve(self_type);
            join!(
                efn.name.namespace,
                CXXBRIDGE,
                CXXVERSION,
                self_type_ident.name.cxx,
                efn.name.rust,
            )
        }
        None => join!(efn.name.namespace, CXXBRIDGE, CXXVERSION, efn.name.rust),
    }
}

pub(crate) fn operator(receiver: &Pair, operator: &'static str) -> Symbol {
    join!(
        receiver.namespace,
        CXXBRIDGE,
        CXXVERSION,
        receiver.cxx,
        "operator",
        operator,
    )
}

// The C half of a function pointer trampoline.
pub(crate) fn c_trampoline(efn: &ExternFn, var: &Pair, types: &Types) -> Symbol {
    join!(extern_fn(efn, types), var.rust, 0)
}

// The Rust half of a function pointer trampoline.
pub(crate) fn r_trampoline(efn: &ExternFn, var: &Pair, types: &Types) -> Symbol {
    join!(extern_fn(efn, types), var.rust, 1)
}

/// Mangles the given type (e.g. `Box<org::rust::Struct>`) into a symbol
/// fragment (`box$org$rust$Struct`) to be used in the name of generic
/// instantiations (`cxxbridge1$box$org$rust$Struct$alloc`) pertaining to that
/// type.
///
/// Generic instantiation is not supported for all types in full generality.
/// This function must handle unsupported types gracefully by returning `None`
/// because it is used early during construction of the data structures that are
/// the input to 'syntax/check.rs', and unsupported generic instantiations are
/// only reported as an error later.
pub(crate) fn typename(t: &Type, types: &TypeNames) -> Option<Symbol> {
    match t {
        Type::Ident(named_type) => {
            let ident = &named_type.rust;
            types
                .resolutions
                .get(ident)
                .map(|res| match types.instance(ident) {
                    Some(instance) => instance.symbol.clone(),
                    None => res.name.to_symbol(),
                })
        }
        Type::CxxVector(ty1) => typename(&ty1.inner, types).map(|s| join!("std", "vector", s)),
        Type::CxxOptional(ty1) => typename(&ty1.inner, types).map(|s| join!("std", "optional", s)),
        Type::RustBox(ty1) => typename(&ty1.inner, types).map(|s| join!("box", s)),
        _ => None,
    }
}

/// Mangles a template instance (e.g. `demo::Handle<demo::Node>`) into a symbol
/// fragment (`cxxbridge1$ext$1$demo$Handle$cxxbridge1$n$2$demo$Node`). The
/// leading `cxxbridge1$ext$1` is the extension protocol version, so these
/// extension-only symbols never collide with upstream symbols or with another
/// version of the protocol.
///
/// Each argument is written as a fragment consisting of a reserved category
/// marker, the number of segments that follow it, and those segments. A named
/// type contributes its own segments; a nested instance contributes the
/// segments of its template followed by the fragments of its arguments. As
/// user-declared names never begin with `cxxbridge`, the fragments can be read
/// back unambiguously and instances with the same template but different
/// arguments never share a symbol.
pub(crate) fn instance(template: &Pair, args: &[InstanceArg], instances: &[Instance]) -> Symbol {
    let mut symbol = symbol::join(&[&CXXBRIDGE, &EXTENSIONS_PROTOCOL, &EXTENSIONS_VERSION]);
    template.write(&mut symbol);
    write_args(&mut symbol, args, instances);
    symbol
}

// Category of an argument that is a named type.
const TYPE_ARGUMENT: &str = "n";
// Category of an argument that is another template instance.
const INSTANCE_ARGUMENT: &str = "t";

fn write_args(symbol: &mut Symbol, args: &[InstanceArg], instances: &[Instance]) {
    for arg in args {
        let category = match arg {
            InstanceArg::Type(_) => TYPE_ARGUMENT,
            InstanceArg::Instance(_) => INSTANCE_ARGUMENT,
        };
        symbol.push(&CXXBRIDGE);
        symbol.push(&category);
        symbol.push(&arg_segments(arg, instances));
        match arg {
            InstanceArg::Type(pair) => pair.write(symbol),
            InstanceArg::Instance(index) => {
                instances[*index].template.write(symbol);
                write_args(symbol, &instances[*index].args, instances);
            }
        }
    }
}

// The number of symbol segments of an argument, not counting its category and
// length markers.
fn arg_segments(arg: &InstanceArg, instances: &[Instance]) -> usize {
    match arg {
        InstanceArg::Type(pair) => pair.namespace.iter().count() + 1,
        InstanceArg::Instance(index) => {
            let instance = &instances[*index];
            instance.template.namespace.iter().count()
                + 1
                + instance
                    .args
                    .iter()
                    .map(|arg| 3 + arg_segments(arg, instances))
                    .sum::<usize>()
        }
    }
}
