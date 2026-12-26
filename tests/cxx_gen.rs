use cxx_gen::{Opt, generate_header_and_cc};
use std::str;

const CXXPREFIX: &str = concat!("cxxbridge1$", env!("CARGO_PKG_VERSION_PATCH"));

const BRIDGE0: &str = r#"
    #[cxx::bridge]
    mod ffi {
        unsafe extern "C++" {
            pub fn do_cpp_thing(foo: &str);
        }
    }
"#;

#[test]
fn test_extern_c_function() {
    let opt = Opt::default();
    let source = BRIDGE0.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let output = str::from_utf8(&generated.implementation).unwrap();
    // To avoid continual breakage we won't test every byte.
    // Let's look for the major features.
    assert!(output.contains(&format!("void {CXXPREFIX}$do_cpp_thing(::rust::Str foo)")));
}

#[test]
fn test_impl_annotation() {
    let mut opt = Opt::default();
    opt.cxx_impl_annotations = Some("ANNOTATION".to_owned());
    let source = BRIDGE0.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let output = str::from_utf8(&generated.implementation).unwrap();
    assert!(output.contains(&format!(
        "ANNOTATION void {CXXPREFIX}$do_cpp_thing(::rust::Str foo)",
    )));
}

const BRIDGE1: &str = r#"
    #[cxx::bridge]
    mod ffi {
        extern "C++" {
            type CppType;
        }

        extern "Rust" {
            fn rust_method_cpp_receiver(self: Pin<&mut CppType>);
        }
    }
"#;

// Ensure that implementing a Rust method on an opaque C++ type only causes
// generation of the member function definition, not a member function
// declaration in a class definition.
//
// The member function declaration will come from whichever header provides the
// C++ class definition.
//
// This allows for developers and crates that are producing both C++ and Rust
// code to have a C++ method implemented in Rust without having to use a free
// function and passing through the C++ "this" as an argument.
#[test]
fn test_extern_rust_method_on_c_type() {
    let opt = Opt::default();
    let source = BRIDGE1.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let header = str::from_utf8(&generated.header).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    // Check that the header doesn't have the Rust method.
    assert!(!header.contains("rust_method_cpp_receiver"));

    // Check that there is a generated C signature bridging to the Rust method.
    assert!(implementation.contains(&format!(
        "void {CXXPREFIX}$CppType$rust_method_cpp_receiver(::CppType &self) noexcept;",
    )));

    // Check that there is an implementation on the C++ class calling the Rust method.
    assert!(implementation.contains("void CppType::rust_method_cpp_receiver() noexcept {"));
    assert!(implementation.contains(&format!(
        "{CXXPREFIX}$CppType$rust_method_cpp_receiver(*this);",
    )));
}

const BRIDGE2: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        unsafe extern "C++" {
            include!("demo/types.hpp");

            type Node;

            #[cxx_template]
            type Handle<T>;

            #[cxx_template]
            type Pair<T, U>;

            #[cxx_instance(Handle<Node>)]
            type NodeHandle;

            #[cxx_instance(Pair<NodeHandle, Node>)]
            type Entry;

            fn inspect(handle: &NodeHandle) -> u32;
            fn make_handle() -> UniquePtr<NodeHandle>;
            fn make_entry() -> UniquePtr<Entry>;
        }
    }
"#;

// A named instance of a template is spelled as the template expression in the
// generated C++. Nothing is declared under the instance's Rust name, and the
// link symbols of its generic instantiations derive from the expression too.
#[test]
fn test_template_instance() {
    let opt = Opt::default();
    let source = BRIDGE2.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let header = str::from_utf8(&generated.header).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    // Only the argument of the instances is an ordinary C++ type to declare.
    assert!(header.contains("using Node = ::demo::Node;"));
    assert!(!header.contains("Handle"));
    assert!(!header.contains("Pair"));
    assert!(!header.contains("NodeHandle"));
    assert!(!header.contains("Entry"));

    let handle = "::demo::Handle< ::demo::Node>";
    let entry = "::demo::Pair< ::demo::Handle< ::demo::Node>, ::demo::Node>";
    assert!(implementation.contains(&format!(
        "::std::uint32_t demo${CXXPREFIX}$inspect({handle} const &handle) noexcept {{"
    )));
    assert!(implementation.contains(&format!(
        "{handle} *demo${CXXPREFIX}$make_handle() noexcept {{"
    )));
    assert!(implementation.contains(&format!(
        "{entry} *demo${CXXPREFIX}$make_entry() noexcept {{"
    )));

    let handle = "cxxbridge1$unique_ptr$demo$Handle$cxxbridge1$n$2$demo$Node$";
    let entry = "cxxbridge1$unique_ptr$demo$Pair$cxxbridge1$t$7$demo$Handle$cxxbridge1$n$2$demo$Node$cxxbridge1$n$2$demo$Node$";
    for symbol in [handle, entry] {
        for operation in ["null", "raw", "get", "release", "drop"] {
            assert!(
                implementation.contains(&format!("{symbol}{operation}(")),
                "{symbol}{operation}"
            );
        }
    }
}

// The generator reports the same problems with template instances as the
// macro does, instead of generating C++ for them.
#[test]
fn test_template_instance_errors() {
    let source = r#"
        #[cxx::bridge(namespace = "demo")]
        mod ffi {
            unsafe extern "C++" {
                #[cxx_template]
                type Pair<T, U>;

                type Node;

                #[cxx_instance(Pair<Node>)]
                type Bad;
            }
        }
    "#
    .parse()
    .unwrap();
    let Err(err) = generate_header_and_cc(source, &Opt::default()) else {
        panic!("expected an error")
    };
    assert!(
        err.to_string()
            .contains("template `Pair` takes 2 type arguments but 1 were supplied")
    );
}

const BRIDGE3: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        unsafe extern "C++" {
            include!("demo/types.hpp");

            type Node;

            #[cfg(cxx_templates)]
            #[cxx_template]
            type Handle<T>;

            #[cfg(cxx_templates)]
            #[cxx_instance(Handle<Node>)]
            type NodeHandle;

            #[cfg(cxx_templates)]
            fn inspect(handle: &NodeHandle) -> u32;

            fn node_name() -> UniquePtr<Node>;
        }
    }
"#;

struct TemplateCfg(bool);

impl cxx_gen::CfgEvaluator for TemplateCfg {
    fn eval(&self, name: &str, _value: Option<&str>) -> cxx_gen::CfgResult {
        if name == "cxx_templates" {
            self.0.into()
        } else {
            cxx_gen::CfgResult::Undetermined {
                msg: format!("unsupported cfg `{name}`"),
            }
        }
    }
}

// A template instance that is disabled by cfg disappears together with its
// template and everything that uses it.
#[test]
fn test_template_instance_cfg() {
    let source: proc_macro2::TokenStream = BRIDGE3.parse().unwrap();

    let mut opt = Opt::default();
    opt.cfg_evaluator = Box::new(TemplateCfg(true));
    let generated = generate_header_and_cc(source.clone(), &opt).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();
    assert!(implementation.contains("::demo::Handle< ::demo::Node>"));
    assert!(implementation.contains("$inspect("));

    let mut opt = Opt::default();
    opt.cfg_evaluator = Box::new(TemplateCfg(false));
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();
    assert!(!implementation.contains("Handle"));
    assert!(!implementation.contains("inspect"));
    assert!(implementation.contains("$node_name("));
}
