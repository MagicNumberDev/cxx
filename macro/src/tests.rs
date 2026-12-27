use crate::expand;
use crate::syntax::file::Module;
use proc_macro2::TokenStream;
use quote::quote;
use syn::File;

fn bridge(cxx_bridge: TokenStream) -> String {
    let module = syn::parse2::<Module>(cxx_bridge).unwrap();
    let tokens = expand::bridge(module).unwrap();
    let file = match syn::parse2::<File>(tokens.clone()) {
        Ok(file) => file,
        Err(err) => {
            eprintln!("The code below is syntactically invalid: {err}:");
            eprintln!("{tokens}");
            panic!("`expand::bridge` should generate syntactically valid code");
        }
    };
    let pretty = prettyplease::unparse(&file);
    eprintln!("{0:/<80}\n{pretty}{0:/<80}", "");
    pretty
}

#[test]
fn test_unique_ptr_with_elided_lifetime_implicit_impl() {
    let rs = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                type Borrowed<'a>;
                fn borrowed(arg: &i32) -> UniquePtr<Borrowed>;
            }
        }
    });

    // It is okay that the return type elides Borrowed's lifetime parameter.
    assert!(rs.contains("pub fn borrowed(arg: &i32) -> ::cxx::UniquePtr<Borrowed>"));

    // But in impl blocks, the lifetime parameter needs to be present.
    assert!(rs.contains("unsafe impl<'a> ::cxx::ExternType for Borrowed<'a> {"));
    assert!(rs.contains("unsafe impl<'a> ::cxx::memory::UniquePtrTarget for Borrowed<'a> {"));

    // Wrong.
    assert!(!rs.contains("unsafe impl ::cxx::ExternType for Borrowed {"));
    assert!(!rs.contains("unsafe impl ::cxx::memory::UniquePtrTarget for Borrowed {"));

    // Potentially okay, but not what we currently do.
    assert!(!rs.contains("unsafe impl ::cxx::ExternType for Borrowed<'_> {"));
    assert!(!rs.contains("unsafe impl ::cxx::memory::UniquePtrTarget for Borrowed<'_> {"));
}

#[test]
fn test_unique_ptr_lifetimes_from_explicit_impl() {
    let rs = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                type Borrowed<'a>;
            }
            impl<'b> UniquePtr<Borrowed<'c>> {}
        }
    });

    // Lifetimes use the name from the extern type.
    assert!(rs.contains("unsafe impl<'a> ::cxx::ExternType for Borrowed<'a>"));

    // Lifetimes use the names written in the explicit impl if one is present.
    assert!(rs.contains("unsafe impl<'b> ::cxx::memory::UniquePtrTarget for Borrowed<'c>"));
}

#[test]
fn test_vec_string() {
    let rs = bridge(quote! {
        mod ffi {
            extern "Rust" {
                fn foo() -> Vec<String>;
            }
        }
    });

    // No substitution of String <=> ::cxx::private::RustString.
    assert!(rs.contains("__return: *mut ::cxx::private::RustVec<::cxx::alloc::string::String>"));
    assert!(rs.contains("fn __foo() -> ::cxx::alloc::vec::Vec<::cxx::alloc::string::String>"));

    let rs = bridge(quote! {
        mod ffi {
            extern "Rust" {
                fn foo(v: &Vec<String>);
            }
        }
    });

    // No substitution of String <=> ::cxx::private::RustString.
    assert!(rs.contains("v: &::cxx::private::RustVec<::cxx::alloc::string::String>"));
    assert!(rs.contains("fn __foo(v: &::cxx::alloc::vec::Vec<::cxx::alloc::string::String>)"));
}

#[test]
fn test_mangling_covers_cpp_namespace_of_vec_elements() {
    let rs = bridge(quote! {
        mod ffi {
            #[namespace = "test_namespace"]
            struct Context { x: i32 }
            impl Vec<Context> {}
        }
    });

    // Mangling must include Context's C++ namespace to avoid colliding the
    // symbol names for two identically named structs in different namespaces.
    assert!(rs.contains("export_name = \"cxxbridge1$rust_vec$test_namespace$Context$set_len\""));
}

#[test]
fn test_struct_with_lifetime() {
    let rs = bridge(quote! {
        mod ffi {
            struct StructWithLifetime<'a> {
                s: &'a str,
            }
            extern "Rust" {
                fn f(_: UniquePtr<StructWithLifetime<>>);
            }
        }
    });

    // Regression test for <https://github.com/dtolnay/cxx/pull/1658#discussion_r2529463814>
    // which generated this invalid code:
    //
    //     impl<'a> ::cxx::memory::UniquePtrTarget for StructWithLifetime < > < 'a > {
    //
    // Invalid syntax in the output code would already have caused the test
    // helper `bridge` to panic above. But for completeness this assertion
    // verifies the intended code has been generated.
    assert!(rs.contains("impl<'a> ::cxx::memory::UniquePtrTarget for StructWithLifetime<'a> {"));

    // Assertions for other places that refer to `StructWithLifetime`.
    assert!(rs.contains("pub struct StructWithLifetime<'a> {"));
    assert!(rs.contains("cast::<StructWithLifetime<'a>>()"));
    assert!(rs.contains("fn __f(arg0: ::cxx::UniquePtr<StructWithLifetime>) {"));
    assert!(rs.contains("impl<'a> self::Drop for super::StructWithLifetime<'a>"));
}

#[test]
fn test_original_lifetimes_used_in_impls() {
    let rs = bridge(quote! {
        mod ffi {
            struct Context<'sess> {
                session: &'sess str,
            }
            struct Server<'srv> {
                ctx: UniquePtr<Context<'srv>>,
            }
            struct Client<'clt> {
                ctx: UniquePtr<Context<'clt>>,
            }
        }
    });

    // Verify which lifetime name ('sess, 'srv, 'clt) gets used for this impl.
    assert!(rs.contains("impl<'sess> ::cxx::memory::UniquePtrTarget for Context<'sess> {"));
}

/// This test covers implicit impl of `Vec<Box<T>>`.
#[test]
fn test_vec_of_box() {
    let rs = bridge(quote! {
        mod ffi {
            extern "Rust" {
                type R;
                fn foo() -> Vec<Box<R>>;
            }
        }
    });

    assert!(rs.contains("unsafe impl ::cxx::private::ImplBox for R {}"));
    assert!(rs.contains("export_name = \"cxxbridge1$box$R$drop\""));

    assert!(rs.contains("unsafe impl ::cxx::private::ImplVec for ::cxx::alloc::boxed::Box<R> {}"));
    assert!(rs.contains("export_name = \"cxxbridge1$rust_vec$box$R$set_len\""));

    // Not supposed to be `RustVec<*mut R>` (which happened in an early draft).
    assert!(rs.contains("__return: *mut ::cxx::private::RustVec<::cxx::alloc::boxed::Box<R>>"));
    assert!(rs.contains("fn __foo() -> ::cxx::alloc::vec::Vec<::cxx::alloc::boxed::Box<R>>"));
}

/// A named instance is an opaque C++ type. Its identity, and the link symbols
/// of the generic instantiations pertaining to it, come from the template
/// expression rather than from the local Rust name.
#[test]
fn test_template_instance() {
    let rs = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                #[cxx_template]
                type Handle<T>;

                #[cxx_template]
                type Pair<T, U>;

                type Node;

                #[cxx_instance(Handle<Node>)]
                type NodeHandle;

                #[cxx_instance(Pair<Node, Handle<Node>>)]
                type NodeEntry;

                #[cxx_instance(Pair<Handle<Node>, Node>)]
                type ReverseEntry;

                fn make_handle() -> UniquePtr<NodeHandle>;
                fn take_entry(entry: UniquePtr<NodeEntry>);
                fn take_reverse_entry(entry: UniquePtr<ReverseEntry>);
            }
        }
    });

    // Discard whitespace and trailing commas so that the assertions do not
    // depend on formatting.
    let rs: String = rs
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .replace(",)", ")");

    // A template is not a type of its own...
    assert!(!rs.contains("structHandle"));
    assert!(!rs.contains("structPair"));
    assert!(!rs.contains("forHandle"));
    assert!(!rs.contains("forPair"));

    // ...while each instance is an ordinary opaque C++ type locally.
    let opaque = "{_private:::cxx::private::Opaque,}";
    assert!(rs.contains(&format!("pubstructNodeHandle{opaque}")));
    assert!(rs.contains(&format!("pubstructNodeEntry{opaque}")));
    assert!(rs.contains(&format!("pubstructReverseEntry{opaque}")));

    // The identity of an instance is the template expression. Its type-level
    // form spells out the template's name, the number of arguments, and each
    // argument.
    let node = "(::cxx::N,::cxx::o,::cxx::d,::cxx::e)";
    let named = format!("({node})");
    let handle =
        format!("((::cxx::H,::cxx::a,::cxx::n,::cxx::d,::cxx::l,::cxx::e),[();1usize],({named}))");
    let pair = "(::cxx::P,::cxx::a,::cxx::i,::cxx::r)";
    assert!(rs.contains(&format!("typeId={handle};")));
    assert!(rs.contains(&format!("typeId=({pair},[();2usize],({named},{handle}));")));
    assert!(rs.contains(&format!("typeId=({pair},[();2usize],({handle},{named}));")));

    // The same holds for the link symbols of generic instantiations. Instances
    // that differ only in the order of their arguments stay distinct.
    let handle = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$Handle$cxxbridge1$n$1$Node$";
    let entry = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$Pair$cxxbridge1$n$1$Node$cxxbridge1$t$5$Handle$cxxbridge1$n$1$Node$";
    let reverse = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$Pair$cxxbridge1$t$5$Handle$cxxbridge1$n$1$Node$cxxbridge1$n$1$Node$";
    for symbol in [handle, entry, reverse] {
        for operation in ["null", "raw", "get", "release", "drop"] {
            assert!(
                rs.contains(&format!("link_name=\"{symbol}{operation}\"")),
                "{symbol}"
            );
        }
    }

    assert!(rs.contains("UniquePtrTargetforNodeHandle{"));
    assert!(rs.contains("UniquePtrTargetforNodeEntry{"));
    assert!(rs.contains("UniquePtrTargetforReverseEntry{"));
}

/// The cfg attributes of a template instance are kept on everything generated
/// for it, so that rustc drops the instance together with its uses.
#[test]
fn test_template_instance_cfg() {
    let rs = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                #[cfg(feature = "has_templates")]
                #[cxx_template]
                type Handle<T>;

                type Node;

                #[cfg(feature = "has_templates")]
                #[cxx_instance(Handle<Node>)]
                type NodeHandle;

                #[cfg(feature = "has_templates")]
                fn make_handle() -> UniquePtr<NodeHandle>;

                fn node() -> UniquePtr<Node>;
            }
        }
    });

    // Discard whitespace so that the assertions do not depend on formatting.
    let rs: String = rs.chars().filter(|c| !c.is_whitespace()).collect();

    let cfg = "#[cfg(feature=\"has_templates\")]";
    for item in [
        "#[repr(C)]pubstructNodeHandle{",
        "#[automatically_derived]unsafeimpl::cxx::ExternTypeforNodeHandle{",
        "pubfnmake_handle()",
        "#[automatically_derived]unsafeimpl::cxx::memory::UniquePtrTargetforNodeHandle{",
    ] {
        assert!(rs.contains(&format!("{cfg}{item}")), "{item}");
    }

    // Types that have nothing to do with the instance are left alone.
    assert!(rs.contains("pubstructNode{"));
    assert!(rs.contains("pubfnnode()"));
    assert!(rs.contains("unsafeimpl::cxx::memory::UniquePtrTargetforNode{"));
}

/// Templates and arguments that share a name but live in different namespaces
/// are different templates and different types. Both make their way into the
/// identity of an instance, so that the instances stay apart.
#[test]
fn test_template_instance_namespaces() {
    let rs = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                #[namespace = "a"]
                type Node;

                #[namespace = "b"]
                #[cxx_name = "Node"]
                type OtherNode;

                #[namespace = "a"]
                #[cxx_template]
                type Handle<T>;

                #[namespace = "b"]
                #[cxx_name = "Handle"]
                #[cxx_template]
                type OtherHandle<T>;

                #[cxx_instance(Handle<Node>)]
                type HandleOfNode;

                #[cxx_instance(Handle<OtherNode>)]
                type HandleOfOtherNode;

                #[cxx_instance(OtherHandle<OtherNode>)]
                type OtherHandleOfOtherNode;

                fn make_handle() -> UniquePtr<HandleOfNode>;
                fn make_handle_of_other_node() -> UniquePtr<HandleOfOtherNode>;
                fn make_other_handle() -> UniquePtr<OtherHandleOfOtherNode>;
            }
        }
    });

    // Discard whitespace and trailing commas so that the assertions do not
    // depend on formatting.
    let rs: String = rs
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .replace(",)", ")");

    // The identity of an instance records the namespace of the template and
    // of each of its arguments.
    let node = "(::cxx::a,(),::cxx::N,::cxx::o,::cxx::d,::cxx::e)";
    let other_node = "(::cxx::b,(),::cxx::N,::cxx::o,::cxx::d,::cxx::e)";
    let handle = "(::cxx::a,(),::cxx::H,::cxx::a,::cxx::n,::cxx::d,::cxx::l,::cxx::e)";
    let other_handle = "(::cxx::b,(),::cxx::H,::cxx::a,::cxx::n,::cxx::d,::cxx::l,::cxx::e)";
    for (template, argument) in [
        (&handle, &node),
        (&handle, &other_node),
        (&other_handle, &other_node),
    ] {
        assert!(
            rs.contains(&format!("typeId=({template},[();1usize],(({argument})));")),
            "{template}<{argument}>"
        );
    }

    // The same holds for the link symbols of the generic instantiations.
    let handle = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$a$Handle$cxxbridge1$n$2$a$Node$";
    let handle_of_other_node =
        "cxxbridge1$unique_ptr$cxxbridge1$ext$2$a$Handle$cxxbridge1$n$2$b$Node$";
    let other_handle = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$b$Handle$cxxbridge1$n$2$b$Node$";
    for symbol in [handle, handle_of_other_node, other_handle] {
        for operation in ["null", "raw", "get", "release", "drop"] {
            assert!(
                rs.contains(&format!("link_name=\"{symbol}{operation}\"")),
                "{symbol}"
            );
        }
    }
}

#[test]
fn native_lvalue_qualification_is_recursive() {
    use crate::syntax::{
        Atom, mangle,
        native_type::{Lvalue, NativeType},
    };
    let make = |reference| {
        let mut value = NativeType::atom(Atom::I32);
        value.reference = reference;
        let mut outer = NativeType::constructor(&quote::format_ident!("CxxOptional")).unwrap();
        outer.push(value).unwrap();
        outer
    };
    let shared = make(Some(Lvalue { mutable: false }));
    let writable = make(Some(Lvalue { mutable: true }));
    assert_eq!(
        shared.to_fully_qualified(),
        "::std::optional< ::std::int32_t const &>"
    );
    assert!(mangle::instance(&shared) != mangle::instance(&writable));
    assert!(mangle::instance(&shared) != mangle::instance(&make(None)));
}

fn compact(rs: &str) -> String {
    rs.chars().filter(|c| !c.is_whitespace()).collect()
}

fn enum_names(rs: &str) -> Vec<String> {
    let file = syn::parse_str::<syn::File>(rs).unwrap();
    let mut names = Vec::new();
    fn visit(items: &[syn::Item], names: &mut Vec<String>) {
        for item in items {
            match item {
                syn::Item::Enum(item) => names.push(item.ident.to_string()),
                syn::Item::Mod(item) => {
                    if let Some((_, items)) = &item.content {
                        visit(items, names);
                    }
                }
                _ => {}
            }
        }
    }
    visit(&file.items, &mut names);
    names
}

#[test]
fn operation_markers_are_unique_per_identity_and_reused_across_crates() {
    let owner = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                include!("composition.hpp");
                type Item;
                type Store;
                #[cxx_template]
                type Entry<T>;
                #[cxx_instance(Entry<Item>)]
                type Row;
                fn entries(s: &Store) -> &CxxVector<CxxOptional<Row>>;
                fn numbers(s: &Store) -> &CxxVector<CxxOptional<i32>>;
                fn pointers(s: &Store) -> &CxxVector<SharedPtr<i32>>;
                fn pair_array_list(s: &Store) -> &CxxList<CxxPair<i32, CxxArray<u16, 3>>>;
                fn other_list(s: &Store) -> &CxxList<CxxPair<i32, CxxArray<u16, 4>>>;
                fn weights(s: &Store) -> &CxxMap<i32, i32>;
            }
            impl CxxVector<CxxOptional<i32>> {}
            impl CxxMap<i32, i32> {}
        }
    });
    let reuse = bridge(quote! {
        mod ffi {
            unsafe extern "C++" {
                include!("composition.hpp");
                #[cxx_name = "Item"]
                type Element = composition_owner::ffi::Item;
                type Store = composition_owner::ffi::Store;
                fn again(s: &Store) -> &CxxVector<CxxOptional<Element>>;
                fn more(s: &Store) -> &CxxVector<CxxOptional<i32>>;
                #[cxx_name = "pointers"]
                fn handles(s: &Store) -> &CxxVector<SharedPtr<i32>>;
                #[cxx_name = "pair_array_list"]
                fn imported_pair_array_list(s: &Store) -> &CxxList<CxxPair<i32, CxxArray<u16, 3>>>;
                #[cxx_name = "other_list"]
                fn imported_other_list(s: &Store) -> &CxxList<CxxPair<i32, CxxArray<u16, 4>>>;
                #[cxx_name = "weights"]
                fn imported_weights(s: &Store) -> &CxxMap<i32, i32>;
            }
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxVector<CxxOptional<i32>> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxVector<SharedPtr<i32>> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxList<CxxPair<i32, CxxArray<u16, 3>>> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxPair<i32, CxxArray<u16, 3>> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxArray<u16, 3> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxList<CxxPair<i32, CxxArray<u16, 4>>> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxPair<i32, CxxArray<u16, 4>> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxArray<u16, 4> {}
            #[cxx_reuse(composition_owner::ffi)]
            impl CxxMap<i32, i32> {}
        }
    });

    let owner_names = enum_names(&owner);
    let mut unique = owner_names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(owner_names.len(), unique.len(), "{owner_names:?}");
    assert_eq!(
        owner_names
            .iter()
            .filter(|name| name.starts_with("cxxbridgeOpsNativeRead_"))
            .count(),
        7
    );
    assert_eq!(
        owner_names
            .iter()
            .filter(|name| name.starts_with("cxxbridgeOpsNativeLookup_"))
            .count(),
        1
    );
    // Existing standard marker names stay unchanged.
    assert!(owner.contains("cxxbridgeOps_3std_6vector_3std_8optional_3std_7int32_t"));
    assert!(owner.contains("cxxbridgeOpsRead_3std_10shared_ptr_3std_7int32_t"));

    let owner_compact = compact(&owner);
    assert_eq!(owner_compact.matches("$measure\"").count(), 7);
    assert_eq!(owner_compact.matches("$project\"").count(), 7);
    assert_eq!(owner_compact.matches("$lookup\"").count(), 1);

    let reuse_names = enum_names(&reuse);
    let mut unique_reuse = reuse_names.clone();
    unique_reuse.sort();
    unique_reuse.dedup();
    assert_eq!(reuse_names.len(), unique_reuse.len(), "{reuse_names:?}");
    let reuse_compact = compact(&reuse);
    for absent in [
        "$measure\"",
        "$project\"",
        "$lookup\"",
        "$read\"",
        "$read_vector$",
        "$drop\"",
        "$clone\"",
        "$new\"",
        "$reserve\"",
        "$try_reserve\"",
    ] {
        assert!(!reuse_compact.contains(absent), "consumer emitted {absent}");
    }
    assert!(reuse_compact.contains("NativeRead<composition_owner::ffi::cxxbridgeOpsNativeRead_"));
    assert!(!reuse_compact.contains("Lookup<"));
    assert!(!reuse_compact.contains("RustRead<"));
}

#[test]
fn aliases_are_only_names_for_checked_signatures() {
    let items = quote! {
        pub mod ffi {
            unsafe extern "C++" {
                fn legacy(v: &CxxVector<i32>) -> UniquePtr<CxxString>;
                fn make() -> UniquePtr<CxxDeque<CxxVariant<i64, CxxString>>>;
                fn consume(arg: UniquePtr<CxxDeque<CxxVariant<i64, CxxString>>>);
            }
        }
    };
    let original = bridge(items.clone());
    let named = bridge(quote! {
        #[cxx_alias(Owned = UniquePtr<CxxDeque<CxxVariant<i64, CxxString>>>)]
        #[cxx_alias(Choice = CxxVariant<i64, CxxString>)]
        #items
    });
    let mut file: File = syn::parse_str(&named).unwrap();
    let syn::Item::Mod(module) = &mut file.items[0] else {
        unreachable!()
    };
    let (_, items) = module.content.as_mut().unwrap();
    let aliases = items.drain(..2).collect::<Vec<_>>();
    for alias in &aliases {
        assert!(matches!(alias, syn::Item::Type(t) if matches!(t.vis, syn::Visibility::Public(_))));
    }
    // Removing only the new names leaves every signature, shim and impl intact.
    assert_eq!(prettyplease::unparse(&file), original);
    assert!(compact(&named).contains("pubtypeChoice=::cxx::CxxVariant<(i64,::cxx::CxxString)>;"));
}

#[test]
fn alias_cfg_and_pointer_access_follow_the_original_uses() {
    let read = compact(&bridge(quote! {
        #[cxx_alias(View = SharedPtr<CxxList<i32>>)]
        #[cxx_alias(Nodes = CxxList<i32>)]
        pub mod ffi {
            unsafe extern "C++" {
                #[cfg(a)]
                fn read(p: &SharedPtr<CxxList<i32>>);
                #[cfg(b)]
                fn inspect(v: &CxxList<i32>);
            }
        }
    }));
    assert!(read.contains("#[cfg(a)]pubtypeView=::cxx::memory::PtrRef<"));
    assert!(read.contains("#[cfg(any(a,b))]pubtypeNodes=::cxx::CxxList<i32>"));
    assert!(!read.contains("SharedPtrTarget"));
    assert!(!read.contains("$drop\""));
    let owned = compact(&bridge(quote! {
        #[cxx_alias(Handle = UniquePtr<CxxList<i32>>)]
        pub mod ffi {
            unsafe extern "C++" {
                #[cfg(a)]
                fn make() -> UniquePtr<CxxList<i32>>;
                #[cfg(b)]
                fn inspect(v: &CxxList<i32>);
            }
        }
    }));
    assert!(owned.contains("#[cfg(a)]pubtypeHandle=::cxx::UniquePtr<"));
    assert!(
        owned.contains("#[cfg(a)]#[automatically_derived]unsafeimpl::cxx::memory::UniquePtrTarget")
    );
    assert_eq!(owned.matches("$drop\"").count(), 1);
}

fn bridge_error(module: TokenStream) -> String {
    expand::bridge(syn::parse2::<Module>(module).unwrap())
        .unwrap_err()
        .into_compile_error()
        .to_string()
}

#[test]
fn alias_selector_cannot_add_or_shadow_a_type() {
    let absent = bridge_error(quote! {
        #[cxx_alias(Owner = UniquePtr<CxxArray<i32, 3>>)]
        mod ffi { unsafe extern "C++" { fn read(v: &CxxArray<i32, 3>); } }
    });
    assert!(absent.contains("cannot request new operations"));
    let extent = bridge_error(quote! {
        #[cxx_alias(Cells = CxxArray<i32, 4>)]
        mod ffi { unsafe extern "C++" { fn read(v: &CxxArray<i32, 3>); } }
    });
    assert!(extent.contains("not used in this bridge"));
    for name in ["cxxbridgeNativeOps", "Duplicate", "Existing", "i32"] {
        let id = quote::format_ident!("{name}");
        let err = bridge_error(quote! {
            #[cxx_alias(Duplicate = CxxList<i32>)]
            #[cxx_alias(#id = CxxList<i32>)]
            mod ffi { unsafe extern "C++" { type Existing; fn read(v: &CxxList<i32>); } }
        });
        assert!(err.contains("duplicate or reserved"), "{err}");
    }
}

#[test]
fn recursive_reuse_checks_the_exact_provider_and_access() {
    let rs = compact(&bridge(quote! {
        #[cxx_alias(Handle = UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
        mod ffi {
            #[cxx_reuse(left::ffi)]
            impl UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>> {}
            #[cxx_reuse(right::ffi)]
            impl CxxVector<SharedPtr<CxxList<u32>>> {}
            unsafe extern "C++" { fn local() -> SharedPtr<CxxList<i64>>; }
        }
    }));
    assert_eq!(rs.matches("NativeRead<left::ffi::").count(), 3);
    assert_eq!(rs.matches("NativeRead<right::ffi::").count(), 1);
    assert!(rs.contains("asleft::ffi::cxxbridgePointerTag<::cxx::memory::UniquePtrKind,false>"));
    assert!(rs.contains("asright::ffi::cxxbridgePointerTag<::cxx::memory::SharedPtrKind,true>"));
    assert!(rs.contains("require_provider<T:::cxx::memory::UniquePtrTarget<"));
    assert!(rs.contains("require_provider<T:::cxx::memory::PointerRead<"));
    assert!(rs.contains("require_provider<T:::cxx::private::VectorRead<"));
    // Only the third (local) type contributes ownership and read symbols.
    for operation in ["$measure\"", "$project\"", "$drop\"", "$clone\""] {
        assert_eq!(rs.matches(operation).count(), 1, "{operation}");
    }
    assert!(!rs.contains("$read\""));
}

#[test]
fn recursive_reuse_reports_the_conflicting_specialization() {
    let error = bridge_error(quote! {
        mod ffi {
            #[cxx_reuse(first)] impl CxxList<CxxArray<i32, 3>> {}
            #[cxx_reuse(second)] impl CxxPair<CxxArray<i32, 3>, u8> {}
        }
    });
    for part in [
        "conflicting providers",
        "::std::array< ::std::int32_t, 3>",
        "`first`",
        "`second`",
        "first provider selected here",
    ] {
        assert!(error.contains(part), "{error}");
    }
    let collision = bridge_error(quote! {
        mod ffi {
            #[cxx_reuse(owner)] impl CxxList<CxxPair<i32, i32>> {}
            impl CxxPair<i32, i32> {}
        }
    });
    assert!(collision.contains("both imported and defined locally"));
    assert!(collision.contains("::std::pair"));
}

#[test]
fn conditional_owner_keeps_read_only_projection() {
    let rs = compact(&bridge(quote! {
        #[cxx_alias(Handle = SharedPtr<CxxList<i32>>)]
        pub mod ffi {
            unsafe extern "C++" {
                fn inspect(p: &SharedPtr<CxxList<i32>>);
                #[cfg(factory)]
                fn make() -> SharedPtr<CxxList<i32>>;
            }
        }
    }));
    let handle = rs
        .split_once("pubtypeHandle=")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert!(handle.ends_with("::Handle"));
    assert!(rs.contains(&format!("fninspect(p:&{handle}")));
    assert!(rs.contains(
        "#[cfg(factory)]#[automatically_derived]unsafeimpl::cxx::memory::SharedPtrTarget"
    ));
    assert!(rs.contains(
        "#[cfg(not(factory))]#[automatically_derived]unsafeimpl::cxx::memory::PointerRead"
    ));
    assert!(rs.contains("typeHandle=::cxx::memory::PtrRef<"));
    for symbol in ["$read\"", "$clone\"", "$drop\""] {
        assert_eq!(rs.matches(symbol).count(), 1, "{symbol}");
    }
}

#[test]
fn reuse_checks_lookup_only_for_explicit_requests() {
    let explicit = compact(&bridge(quote! {
        mod ffi { #[cxx_reuse(owner)] impl CxxMap<i32, i32> {} }
    }));
    let nested = compact(&bridge(quote! {
        mod ffi { #[cxx_reuse(owner)] impl CxxList<CxxMap<i32, i32>> {} }
    }));
    assert!(explicit.contains("+owner::cxxbridgeLookup"));
    assert!(!nested.contains("+owner::cxxbridgeLookup"));
    for rs in [explicit, nested] {
        assert!(rs.contains("NativeVisit<owner::cxxbridgeOpsNativeRead_"));
        assert!(!rs.contains("pubtypecxxbridgeOpsNativeRead_"));
    }
}

#[test]
fn codec_arguments_do_not_instantiate_rust_operations() {
    let expand = |via: TokenStream| {
        bridge(quote! {
            mod ffi {
                unsafe extern "C++" {
                    #[cxx_template]
                    type Wrapper<T>;
                    #[cxx_instance(Wrapper<i32>)]
                    type Named;
                    #[cxx_arg(name = value, via = #via, scoped)]
                    #[cxx_return(via = #via)]
                    fn convert(value: String) -> Result<i32>;
                }
            }
        })
    };
    let legacy = expand(quote!("vendor::Legacy"));
    assert_eq!(legacy, expand(quote!(vendor::Legacy)));
    assert_eq!(
        legacy,
        expand(quote! {
            ::vendor::Adapter<vendor::Inner<Named>, CxxVector<CxxOptional<CxxString>>, SharedPtr<CxxList<i32>>>
        })
    );
}

#[test]
fn codec_template_argument_borrows_follow_named_instances() {
    for (named, via) in [
        (quote!(), quote!(vendor::Wrap<demo::Codec<CxxList<Alias>>>)),
        (
            quote!(
                #[cxx_instance(Holder<Alias>)]
                type Named;
            ),
            quote!(vendor::Wrap<Named>),
        ),
    ] {
        let err = bridge_error(quote! {
            mod ffi {
                unsafe extern "C++" {
                    type Hidden = crate::Wrapper<&'static str>;
                    type Alias = self::Hidden;
                    #[cxx_template] type Holder<T>;
                    #named
                    #[cxx_return(via = #via)]
                    fn convert() -> Result<i32>;
                }
            }
        });
        assert!(err.contains("cannot erase a borrowed lifetime"), "{err}");
    }
}

#[test]
fn codec_template_syntax_is_closed() {
    for (via, expected) in [
        (quote!(Wrap<i32>), "qualified codec name"),
        (quote!(demo::Wrap<>), "expected a codec template argument"),
        (quote!(demo::Wrap<Unknown>), "unsupported type: Unknown"),
        (quote!(demo::Wrap<CxxPair<i32>>), "takes 2 type arguments"),
        (
            quote!(demo::Wrap<demo::Leaf<CxxStringView>>),
            "cannot erase string view lifetimes",
        ),
        (
            quote!(demo::Wrap<CxxVector<String>>),
            "Rust String cannot be used",
        ),
        (
            quote!(demo::Wrap<3>),
            "integer arguments require an array extent",
        ),
        (quote!("demo::Wrap<int>"), "unexpected token"),
        (quote!(demo::Wrap<&i32>), "expected identifier"),
    ] {
        let err = bridge_error(quote! {
            mod ffi {
                unsafe extern "C++" {
                    #[cxx_arg(name = x, via = #via)]
                    fn convert(x: i32) -> Result<()>;
                }
            }
        });
        assert!(err.contains(expected), "{via}: {err}");
    }
    let err = bridge_error(quote! {
        mod ffi {
            unsafe extern "C++" {
                #[cxx_return(via = demo::Wrap<i32>)]
                #[cxx_return(via = demo::Other)]
                fn convert() -> Result<i32>;
            }
        }
    });
    assert!(err.contains("duplicate #[cxx_return]"), "{err}");
}

#[test]
fn codec_and_native_templates_share_a_depth_budget() {
    use crate::syntax::native_type::MAX_DEPTH;
    let mut via = quote!(CxxVector<CxxOptional<i32>>);
    for _ in 2..MAX_DEPTH {
        via = quote!(demo::Wrap<#via>);
    }
    let module = |via: TokenStream| {
        quote! {
            mod ffi {
                unsafe extern "C++" {
                    #[cxx_return(via = #via)]
                    fn convert() -> Result<i32>;
                }
            }
        }
    };
    bridge(module(via.clone()));
    assert!(bridge_error(module(quote!(demo::Outer<#via>))).contains("nested too deeply"));
}

#[test]
fn codec_resolution_skips_only_provably_disabled_templates() {
    let module = |cfg: TokenStream| {
        quote! {
            mod ffi {
                unsafe extern "C++" {
                    #[cfg(#cfg)]
                    #[cxx_return(via = demo::Wrap<Missing>)]
                    fn load() -> Result<i32>;
                }
            }
        }
    };
    for disabled in [
        quote!(any()),
        quote!(not(all())),
        quote!(all(feature = "x", any())),
    ] {
        bridge(module(disabled));
    }
    for active in [
        quote!(all()),
        quote!(feature = "x"),
        quote!(not(feature = "x")),
        quote!(any(feature = "x", all())),
    ] {
        let err = bridge_error(module(active));
        assert!(err.contains("unsupported type: Missing"), "{err}");
    }
}

#[test]
fn codec_native_arguments_distinguish_const_generics_from_borrows() {
    let module = |items: TokenStream| {
        quote! {
            mod ffi {
                unsafe extern "C++" {
                    type Fixed = crate::Fixed<4>;
                    #[cxx_template] type Holder<T>;
                    #[cxx_instance(Holder<Fixed>)] type Wrapped;
                    #items
                }
            }
        }
    };
    bridge(module(quote!()));
    bridge(module(quote! {
        #[cxx_return(via = demo::Wrap<Fixed, Wrapped>)]
        fn load() -> Result<i32>;
    }));
    // A native template argument makes no promise about the ABI of a Repr.
    let err = bridge_error(module(quote! {
        #[cxx_return(via = demo::Wrap<i32>)]
        fn load() -> Result<UniquePtr<Fixed>>;
    }));
    assert!(
        err.contains("requires an owning or by-value return type"),
        "{err}"
    );
}

#[test]
fn codec_native_constructors_respect_declarations() {
    let module = |declaration: TokenStream, ty: TokenStream| {
        quote! {
            mod ffi {
                unsafe extern "C++" {
                    #declaration
                    #[cxx_return(via = vendor::Wrap<#ty>)]
                    fn load() -> Result<i32>;
                }
            }
        }
    };
    let ordinary = quote!(
        type CxxOptional;
    );
    bridge(module(ordinary.clone(), quote!(CxxOptional)));
    let err = bridge_error(module(ordinary, quote!(CxxOptional<i32>)));
    assert!(
        err.contains("conflicts with a declared type named CxxOptional"),
        "{err}"
    );
    bridge(module(
        quote!(
            #[cxx_template]
            type CxxOptional<T>;
        ),
        quote!(CxxOptional<i32>),
    ));
}
