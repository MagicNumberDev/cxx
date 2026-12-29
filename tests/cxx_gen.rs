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
fn native_credential_requires_no_container_operations() {
    let source = r#"#[cxx::bridge] mod ffi { unsafe extern "C++" {
        type Node;
        fn observe(v: CxxRef<CxxVector<CxxOptional<Node>>>);
        unsafe fn write(v: CxxMut<CxxVector<CxxOptional<Node>>>);
        fn pointer(p: CxxRef<SharedPtr<i32>>);
    }}"#;
    let generated = generate_header_and_cc(source.parse().unwrap(), &Opt::default()).unwrap();
    let cc = str::from_utf8(&generated.implementation).unwrap();
    assert!(cc.contains("::std::vector<::std::optional<::Node>> const &"));
    assert!(cc.contains("::std::vector<::std::optional<::Node>> &"));
    for op in [
        "$read(",
        "$size(",
        "$has_value(",
        "$get(",
        "$drop(",
        "$reserve(",
    ] {
        assert!(!cc.contains(op), "{op}");
    }
}

#[test]
fn native_reference_contracts() {
    for (decl, diagnostic) in [
        (
            "fn borrowed(self:CxxMut<A>) -> Pin<&mut A>;",
            "safe Rust borrow",
        ),
        (
            "fn writable(self:CxxRef<A>) -> CxxMut<A>;",
            "access permission",
        ),
        ("fn free<'a>() -> CxxMut<'a, A>;", "matching input"),
        (
            "fn save(cb: fn(CxxMut<'static,A>));",
            "fresh elided lifetime",
        ),
        (
            "fn save<'a>(cb: fn(CxxRef<'a,A>));",
            "fresh elided lifetime",
        ),
        (
            "fn save(cb: fn(Option<CxxMut<'static,A>>));",
            "fresh elided lifetime",
        ),
        (
            "fn escape(cb: fn(CxxMut<A>) -> CxxMut<A>);",
            "cannot return a native reference",
        ),
        (
            "fn escape(cb: fn(CxxRef<A>) -> &A);",
            "cannot return a borrow",
        ),
        ("fn empty<'a>() -> Option<CxxRef<'a, A>>;", "matching input"),
        (
            "fn promote(a: Option<CxxRef<A>>) -> Option<CxxMut<A>>;",
            "access permission",
        ),
        (
            "fn store(a: &CxxVector<Option<CxxMut<A>>>);",
            "cannot be stored",
        ),
        ("fn reset(a: Option<CxxMut<CxxOptional<A>>>);", "unsafe fn"),
        (
            "fn outer(a: Option<Option<CxxRef<A>>>);",
            "cannot be nested",
        ),
        (
            "fn receiver(self: Option<CxxMut<A>>);",
            "cannot be optional",
        ),
        (
            "fn extract(a: Option<CxxRef<A>>) -> &A;",
            "safe Rust borrow",
        ),
        (
            "fn wrong<'a,'b>(v:CxxRef<'a,A>) -> CxxRef<'b,A>;",
            "matching input",
        ),
        ("fn promote(v:CxxRef<A>) -> CxxMut<A>;", "access permission"),
        ("fn promote(v:&A) -> CxxMut<A>;", "access permission"),
        (
            "fn exclusive(v:CxxMut<A>) -> Pin<&mut A>;",
            "safe Rust borrow",
        ),
        ("fn shared(v:CxxRef<A>) -> &A;", "safe Rust borrow"),
        ("fn invalidate(v:CxxMut<CxxVector<u32>>);", "unsafe fn"),
        ("fn nested(v:&CxxVector<CxxMut<A>>);", "cannot be stored"),
        ("fn nested(v:&CxxVector<CxxRef<A>>);", "cannot be stored"),
        ("fn nested(v:Vec<CxxRef<A>>);", "cannot be stored"),
        ("fn alias(v:CxxMut<&A>);", "C++ object type"),
        ("fn store(v: &CxxMut<A>);", "call boundary"),
        (
            "fn choose(a:CxxMut<A>, b:CxxMut<A>)->CxxMut<A>;",
            "matching input",
        ),
        (
            "#[cxx_arg(name = \"v\", via = \"demo::Codec\")] fn convert(v:CxxMut<A>) -> Result<()>;",
            "requires an owning",
        ),
    ] {
        let src =
            format!("#[cxx::bridge] mod ffi {{ unsafe extern \"C++\" {{ type A; {decl} }} }}");
        let Err(e) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
            panic!("unexpected success for {decl}");
        };
        assert!(e.to_string().contains(diagnostic), "{decl}: {e}");
    }
}

fn check_borrow_signature(decl: &str, diagnostic: Option<&str>) {
    let src = format!(
        r#"#[cxx::bridge] mod ffi {{
        struct View<'v> {{ text: &'v str }}
        struct Outer<'o> {{ views: [View<'o>; 2] }}
        struct Owned {{ text: String }}
        unsafe extern "C++" {{
            type A;
            type B;
            {decl}
        }}
    }}"#
    );
    match (
        generate_header_and_cc(src.parse().unwrap(), &Opt::default()),
        diagnostic,
    ) {
        (Ok(_), None) => {}
        (Ok(_), Some(expected)) => panic!("accepted {decl}, expected {expected}"),
        (Err(e), Some(expected)) => assert!(e.to_string().contains(expected), "{decl}: {e}"),
        (Err(e), None) => panic!("{decl}: {e}"),
    }
}

#[test]
fn recursive_borrow_contracts() {
    for ret in [
        "&'a str",
        "View<'a>",
        "Result<View<'a>>",
        "Outer<'a>",
        "Vec<View<'a>>",
    ] {
        check_borrow_signature(
            &format!("fn f<'a>(x: CxxRef<'a, A>) -> {ret};"),
            Some("safe Rust borrow"),
        );
    }
    check_borrow_signature(
        "fn f<'a>(x: CxxRef<'a, A>, text: &'a str) -> Outer<'a>;",
        Some("safe Rust borrow"),
    );
    check_borrow_signature(
        "fn f(cb: fn(CxxRef<A>) -> Outer<'static>);",
        Some("scoped native callback"),
    );
    check_borrow_signature("fn f(x: CxxRef<A>) -> Owned;", None);
    check_borrow_signature("fn f<'a>(x: &'a A) -> View<'a>;", None);
    check_borrow_signature("fn f(cb: fn(CxxRef<A>) -> Owned);", None);
}

#[test]
fn native_projection_permissions() {
    for decl in [
        "fn f(x: CxxRef<A>) -> CxxMut<B>;",
        "fn f<'a>(x: CxxRef<'a, A>) -> CxxMut<'a, B>;",
        "fn f(self: CxxRef<A>) -> CxxMut<B>;",
        "fn f<'a>(self: CxxRef<'a, A>) -> CxxMut<'a, B>;",
        "fn f<'a>(self: &'a A) -> CxxMut<'a, B>;",
        "unsafe fn f(self: CxxRef<A>) -> CxxMut<A>;",
        "unsafe fn f(self: CxxRef<A>) -> CxxMut<i32>;",
        "unsafe fn f<'a, 'b>(self: CxxRef<'a, A>) -> CxxMut<'b, B>;",
        "unsafe fn f(x: CxxRef<A>) -> CxxMut<B>;",
        "fn f(self: CxxRef<A>, other: CxxMut<B>) -> CxxMut<B>;",
        "fn f<'a>(x: CxxRef<'a, A>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
        "fn f<'a>(self: CxxRef<'a, A>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
        "fn f<'a>(x: Outer<'a>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
    ] {
        check_borrow_signature(decl, Some("matching input lifetime and access permission"));
    }
    for decl in [
        "unsafe fn f(self: CxxRef<A>) -> CxxMut<B>;",
        "unsafe fn f<'a>(self: &'a A) -> CxxMut<'a, B>;",
        "fn f(x: CxxMut<A>) -> CxxMut<B>;",
        "fn f(self: CxxMut<A>, other: CxxRef<B>) -> CxxMut<B>;",
        "fn f<'a, 'b>(x: Outer<'b>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
        "fn f<'a, 'b>(x: CxxRef<'b, A>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
    ] {
        check_borrow_signature(decl, None);
    }
}

#[test]
fn native_return_tracks_inner_and_receiver_lifetimes() {
    for decl in [
        "fn f<'a>(self: CxxMut<'a, A>, x: CxxRef<'a, B>) -> CxxMut<B>;",
        "fn f<'a>(self: CxxMut<'a, A>, x: CxxRef<'a, B>) -> CxxMut<'a, B>;",
        "fn f<'a>(self: Pin<&'a mut A>, x: CxxRef<'a, B>) -> CxxMut<B>;",
        "fn f<'a, 'b>(x: CxxRef<'b, Outer<'a>>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
        "fn f<'a, 'b>(x: &'b Outer<'a>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
    ] {
        check_borrow_signature(decl, Some("matching input lifetime and access permission"));
    }
    for decl in [
        "fn f<'a, 'b>(self: CxxMut<'a, A>, x: CxxRef<'b, B>) -> CxxMut<B>;",
        "fn f<'a, 'b>(self: Pin<&'a mut A>, x: CxxRef<'b, B>) -> CxxMut<B>;",
        "fn f<'a, 'b>(x: CxxRef<'b, Outer<'b>>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;",
        "fn f(x: CxxMut<A>, cb: fn()) -> CxxMut<A>;",
        "fn f(x: CxxMut<A>, cb: fn(u32) -> u32) -> CxxMut<A>;",
        "fn f<'a>(x: CxxMut<'a, A>, cb: fn()) -> CxxMut<'a, A>;",
    ] {
        check_borrow_signature(decl, None);
    }
    // A callback is still not an owning codec argument.
    check_borrow_signature(
        "#[cxx_arg(name = cb, via = demo::Adapter)] fn f(cb: fn()) -> Result<()>;",
        Some("requires an owning"),
    );
}

#[test]
fn codec_representations_are_owned_recursively() {
    for decl in [
        r#"#[cxx_return(via = "demo::Codec")] fn f<'a>(x: &'a A) -> Result<Outer<'a>>;"#,
        r#"#[cxx_return(native = B, via = "demo::Codec")] fn f<'a>(x: &'a A) -> Result<Vec<View<'a>>>;"#,
        r#"#[cxx_arg(name = "x", via = "demo::Codec")] fn f<'a>(x: Outer<'a>) -> Result<()>;"#,
        r#"#[cxx_arg(name = "x", native = B, via = "demo::Codec")] fn f<'a>(x: Vec<View<'a>>) -> Result<()>;"#,
        r#"type Alias = crate::Wrapper<&'static str>; #[cxx_return(via = "demo::Codec")] fn f() -> Result<UniquePtr<Alias>>;"#,
    ] {
        check_borrow_signature(decl, Some("requires an owning"));
    }
    check_borrow_signature(
        r#"#[cxx_return(via = "demo::Codec")] fn f() -> Result<Owned>;"#,
        None,
    );
}

#[test]
fn borrow_analysis_tracks_instantiations_and_aliases() {
    // Visiting View<'b> first must not suppress the later View<'a>.
    let pair = "struct Pair<'x, 'y> { first: View<'y>, second: View<'x> }";
    let decl = "fn f<'a, 'b>(x: Pair<'a, 'b>, y: CxxMut<'a, B>) -> CxxMut<'a, B>;";
    let src = format!(
        r#"#[cxx::bridge] mod ffi {{
        struct View<'v> {{ text: &'v str }}
        {pair}
        unsafe extern "C++" {{ type B; {decl} }}
    }}"#
    );
    let Err(err) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
        panic!("missed second lifetime in {decl}");
    };
    assert!(err.to_string().contains("access permission"), "{err}");
    for (path, expected) in [
        ("Inner", Some("requires an owning")),
        ("self::Inner", Some("requires an owning")),
        ("crate::external::Inner", None),
        ("super::Inner", None),
        ("self::external::Inner", None),
        ("::other::Inner", None),
    ] {
        let decl = format!(
            r#"type Inner = crate::Wrapper<&'static str>; type Alias = {path};
            #[cxx_return(via = "demo::Codec")] fn f() -> Result<UniquePtr<Alias>>;"#
        );
        check_borrow_signature(&decl, expected);
    }
    // A recursive field must not cause unbounded traversal or mask a sibling.
    let src = r#"#[cxx::bridge] mod ffi {
        struct Node<'a> { children: Vec<Node<'a>>, text: &'a str }
        unsafe extern "C++" { type A; fn f<'a>(x: CxxRef<'a, A>) -> Node<'a>; }
    }"#;
    let Err(err) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
        panic!("missed borrow in recursive structure");
    };
    assert!(err.to_string().contains("safe Rust borrow"), "{err}");
}

#[test]
fn scoped_codec_is_explicit() {
    for (attr, scoped) in [
        (r#"name = "x", via = "demo::OwnerCodec::CxxScoped""#, false),
        ("name = x, via = demo::CxxScoped", false),
        ("name = x, via = demo::OwnerCodec::CxxScoped, scoped", true),
        (r#"name = "x", via = "demo::Adapter", scoped"#, true),
        ("name = x, native = A, via = demo::Adapter, scoped", true),
    ] {
        let src = format!(
            r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{
            type A;
            #[cxx_arg({attr})]
            fn f(x: UniquePtr<A>) -> Result<u32>;
        }} }}"#
        );
        let generated = generate_header_and_cc(src.parse().unwrap(), &Opt::default()).unwrap();
        let cc = str::from_utf8(&generated.implementation).unwrap();
        assert_eq!(cc.contains("::lift("), !scoped, "{attr}");
        assert_eq!(cc.contains("::prepare("), scoped, "{attr}");
        assert_eq!(cc.contains("::view("), scoped, "{attr}");
    }
    check_borrow_signature(
        "#[cxx_arg(name = x, via = demo::CxxScoped)] fn f<'a>(x: UniquePtr<A>, s: &'a str) -> Result<View<'a>>;",
        None,
    );
    check_borrow_signature(
        "#[cxx_arg(name = x, via = demo::Adapter, scoped)] fn f<'a>(x: UniquePtr<A>, s: &'a str) -> Result<View<'a>>;",
        Some("scoped codec cannot return"),
    );
}

#[test]
fn scoped_codec_flag_syntax() {
    for (attr, message) in [
        (
            "cxx_return(via = demo::Adapter, scoped)",
            "only supported on #[cxx_arg]",
        ),
        (
            "cxx_arg(name = x, via = demo::Adapter, scoped, scoped)",
            "duplicate `scoped`",
        ),
        (
            "cxx_arg(name = x, via = demo::Adapter, scoped = true)",
            "takes no value",
        ),
        (
            "cxx_arg(name = x, scoped, via = demo::Adapter)",
            "expected `via`",
        ),
        (
            "cxx_arg(name = self, via = demo::Adapter, scoped)",
            "cannot convert the receiver",
        ),
    ] {
        check_borrow_signature(
            &format!("#[{attr}] fn f(x: UniquePtr<A>) -> Result<u32>;"),
            Some(message),
        );
    }
}

#[test]
fn scoped_codec_storage_cannot_escape() {
    let attr = "#[cxx_arg(name = owner, via = demo::OwnerCodec::CxxScoped, scoped)]";
    for ret in [
        "&'a str",
        "Outer<'a>",
        "Vec<View<'a>>",
        "CxxStringView<'a>",
        "CxxRef<'a, A>",
        "Option<CxxRef<'a, A>>",
    ] {
        let decl = format!("{attr} fn f<'a>(other: &'a A, owner: UniquePtr<A>) -> Result<{ret}>;");
        check_borrow_signature(&decl, Some("scoped codec cannot return"));
    }
    check_borrow_signature(
        &format!("{attr} unsafe fn f<'a>(owner: UniquePtr<A>, other: &'a A) -> Result<Outer<'a>>;"),
        Some("scoped codec cannot return"),
    );
    for ret in ["CxxRef<'a, A>", "CxxStringView<'a>", "Outer<'a>"] {
        let decl = format!(
            r#"{attr} #[cxx_return(via = "demo::Lower")]
            fn f<'a>(owner: UniquePtr<A>, other: &'a A) -> Result<{ret}>;"#
        );
        check_borrow_signature(&decl, Some("requires an owning"));
    }
    check_borrow_signature(
        &format!(
            r#"{attr} #[cxx_return(via = "demo::Lower")]
        fn f(owner: UniquePtr<A>) -> Result<Owned>;"#
        ),
        None,
    );
    check_borrow_signature(
        r#"#[cxx_arg(name = "owner", via = "demo::CxxScoped::Other")]
        fn f<'a>(owner: UniquePtr<A>, other: &'a A) -> Result<View<'a>>;"#,
        None,
    );
    for ret in ["()", "Owned", "Vec<Owned>", "UniquePtr<B>"] {
        check_borrow_signature(
            &format!("{attr} fn f(owner: UniquePtr<A>) -> Result<{ret}>;"),
            None,
        );
    }
}

#[test]
fn span_requires_a_slice_and_matching_permission() {
    for (decl, diagnostic) in [
        ("fn raw(v: CxxSpan<i32>);", "expected CxxSpan"),
        (
            "fn wrong(v: CxxSpan<&[i32]>) -> CxxSpan<&mut [i32]>;",
            "exclusive input",
        ),
        (
            "fn other<'a,'b>(v: CxxSpan<&'a mut [i32]>, w: &'b i32) -> CxxSpan<&'b mut [i32]>;",
            "exclusive input",
        ),
        ("fn free<'a>() -> CxxSpan<&'a [i32]>;", "input borrow"),
        (
            "fn invalid(x: &CxxSpan<&[i32]>);",
            "by-value bridge boundary",
        ),
    ] {
        let src = format!("#[cxx::bridge] mod ffi {{ unsafe extern \"C++\" {{ {decl} }} }}");
        let Err(e) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
            panic!("unexpected success for {decl}");
        };
        assert!(e.to_string().contains(diagnostic), "{e}");
    }
}

#[test]
fn rust_option_uses_a_separate_value_carrier() {
    for (decl, diagnostic) in [
        ("fn borrow(v: &Option<i32>);", "by-value bridge boundary"),
        (
            "fn inside(v: &CxxOptional<Option<i32>>);",
            "by-value bridge boundary",
        ),
        ("fn raw(v: Option<*const u8>);", "owned bridge value"),
        ("fn invalid(v: Option<CxxString>);", "owned bridge value"),
        (
            "fn borrowed(v: Option<CxxStringView<'_>>);",
            "owned bridge value",
        ),
        ("fn wrong(v: Option<u8,i8>);", "expected 1 type argument"),
    ] {
        let src = format!("#[cxx::bridge] mod ffi {{ unsafe extern \"C++\" {{ {decl} }} }}");
        let Err(e) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
            panic!("unexpected success for {decl}");
        };
        assert!(e.to_string().contains(diagnostic), "{e}");
    }
}

#[test]
fn native_string_identity_and_ownership() {
    for (decl, diagnostic) in [
        ("fn pass(s: CxxU16String);", "passing C++ string by value"),
        ("fn take() -> CxxWString;", "returning C++ string by value"),
        ("fn write(s: &mut CxxU32String);", "requires a pin"),
        (
            "fn wrong(s: &CxxBasicString<u16>);",
            "native character type",
        ),
        (
            r#"#[namespace = "std"] #[cxx_template] type basic_string<C>;
           #[cxx_instance(basic_string<CxxChar16>)] type Alias;
           fn borrow(a: &Alias, b: &CxxU16String);"#,
            "same native type",
        ),
        (
            "#[cxx_template] type Tag<T>; #[cxx_instance(Tag<CxxBasicString<CxxChar16>>)] type A;
          #[cxx_instance(Tag<CxxU16String>)] type B;",
            "already named `A`",
        ),
    ] {
        let src = format!("#[cxx::bridge] mod ffi {{ unsafe extern \"C++\" {{ {decl} }} }}");
        let Err(e) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
            panic!("unexpected success for {decl}");
        };
        assert!(e.to_string().contains(diagnostic), "{e}");
    }
}

#[test]
fn native_view_lifetimes_and_representation() {
    for (decl, diagnostic) in [
        (
            "fn escaped<'a>() -> CxxU16StringView<'a>;",
            "tied to an input borrow",
        ),
        (
            "fn wrong<'a,'b>(x: &'a CxxString) -> CxxStringView<'b>;",
            "tied to an input borrow",
        ),
        ("fn missing(x: CxxStringView);", "one lifetime parameter"),
        (
            "fn alias(x: &CxxStringView<'_>);",
            "by-value bridge boundary",
        ),
        (
            "fn invalid(x: CxxBasicStringView<'_, u16>);",
            "native character type",
        ),
        (
            "#[cxx_arg(name = \"x\", via = \"demo::Codec\")] fn convert(x: CxxStringView<'_>) -> Result<()>;",
            "requires an owning",
        ),
    ] {
        let src = format!("#[cxx::bridge] mod ffi {{ unsafe extern \"C++\" {{ {decl} }} }}");
        let Err(e) = generate_header_and_cc(src.parse().unwrap(), &Opt::default()) else {
            panic!("unexpected success for {decl}");
        };
        assert!(e.to_string().contains(diagnostic), "{e}");
    }
}

#[test]
fn test_extern_c_function() {
    let opt = Opt::default();
    let source = BRIDGE0.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let output = str::from_utf8(&generated.implementation).unwrap();
    // To avoid continual breakage we won't test every byte.
    // Let's look for the major features.
    assert!(output.contains(&format!("void {CXXPREFIX}$do_cpp_thing(::rust::Str foo)")));
    // A bridge without extension features does not require the extension
    // protocol version.
    assert!(!output.contains("CXXBRIDGE1_EXTENSIONS_VERSION"));
    assert!(!output.lines().any(|line| line == "#include \"rust/cxx.h\""));
}

// A fork extension in the same module must not change the calling convention
// or move existing functions and container operations into a new symbol family.
#[test]
fn test_upstream_bridge_abi() {
    let upstream = include_str!("abi/bridge.rs");
    let mixed = upstream.replace(
        "type Node;",
        "type Node; fn inspect(opt: &CxxOptional<Node>);",
    );
    for (source, extensions) in [(upstream, false), (mixed.as_str(), true)] {
        let generated = generate_header_and_cc(source.parse().unwrap(), &Opt::default()).unwrap();
        let header = str::from_utf8(&generated.header).unwrap();
        let cc = str::from_utf8(&generated.implementation).unwrap();
        for output in [header, cc] {
            assert_eq!(output.contains("CXXBRIDGE1_EXTENSIONS_VERSION"), extensions);
            // Embedded runtime definitions have a commented-out #include.
            for include in ["#include \"rust/cxx.h\"", "#include <optional>"] {
                let included = output.lines().any(|line| line.trim() == include);
                assert_eq!(included, extensions, "{include}");
            }
        }
        assert!(header.contains(
            "::std::uint32_t visit(::abi::Node const &node, ::abi::Point const &point) noexcept;",
        ));
        for signature in [
            "::std::vector<::abi::Node> *abi$PREFIX$nodes() noexcept",
            "void abi$PREFIX$first(::std::vector<::abi::Node> const &items, ::abi::Node const **return$) noexcept",
            "void abi$PREFIX$shared(::abi::Node const &node, ::std::shared_ptr<::abi::Node> *return$) noexcept",
            "::abi::Node *abi$PREFIX$own() noexcept",
            "::std::uint32_t abi$PREFIX$visit(::abi::Node const &node, ::abi::Point const &point) noexcept",
            "::std::size_t cxxbridge1$std$vector$abi$Node$size(::std::vector<::abi::Node> const &s) noexcept",
            "void cxxbridge1$unique_ptr$std$vector$abi$Node$drop(::std::unique_ptr<::std::vector<::abi::Node>> *ptr) noexcept",
            "void cxxbridge1$shared_ptr$abi$Node$drop(::std::shared_ptr<::abi::Node> *self) noexcept",
            "void cxxbridge1$unique_ptr$abi$Node$drop(::std::unique_ptr<::abi::Node> *ptr) noexcept",
        ] {
            let signature = signature.replace("PREFIX", CXXPREFIX);
            assert_eq!(cc.matches(&signature).count(), 1, "{signature}");
        }
    }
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
    // The SDK header doesn't have to include rust/cxx.h itself.
    for output in [header, implementation] {
        let include = output.find("#include \"rust/cxx.h\"").unwrap();
        let guard = output
            .find("#if !defined(CXXBRIDGE1_EXTENSIONS_VERSION)")
            .unwrap();
        assert!(include < guard);
    }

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

    let handle = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$demo$Handle$cxxbridge1$n$2$demo$Node$";
    let entry = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$demo$Pair$cxxbridge1$t$7$demo$Handle$cxxbridge1$n$2$demo$Node$cxxbridge1$n$2$demo$Node$";
    for symbol in [handle, entry] {
        for operation in ["null", "raw", "get", "release", "drop"] {
            assert!(
                implementation.contains(&format!("{symbol}{operation}(")),
                "{symbol}{operation}"
            );
        }
    }
}

#[test]
fn test_extension_header_included_once() {
    let source = BRIDGE2.replace("demo/types.hpp", "rust/cxx.h");
    let generated = generate_header_and_cc(source.parse().unwrap(), &Opt::default()).unwrap();
    for bytes in [&generated.header, &generated.implementation] {
        let output = str::from_utf8(bytes).unwrap();
        assert_eq!(output.matches("#include \"rust/cxx.h\"").count(), 1);
    }
}

#[test]
fn test_shared_type_cannot_alias_template_instance() {
    let source = include_str!("ui/template_shared_collision.rs");
    let Err(err) = generate_header_and_cc(source.parse().unwrap(), &Opt::default()) else {
        panic!("accepted a shared type with a different C++ spelling");
    };
    assert!(err.to_string().contains("a shared type cannot also name"));
}

#[test]
fn test_template_expansion_limits() {
    use std::fmt::Write as _;

    fn check(declarations: &str, expected: Option<&str>) {
        let source = format!(
            r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{
                type Node;
                #[cxx_template] type H<T>;
                #[cxx_template] type Pair<T, U>;
                {declarations}
            }} }}"#
        );
        let result = generate_header_and_cc(source.parse().unwrap(), &Opt::default());
        if let Some(message) = expected {
            let Err(err) = result else {
                panic!("expected {message}")
            };
            assert!(err.to_string().contains(message), "{err}");
        } else {
            result.unwrap();
        }
    }

    let too_deep = Some("template instance is nested too deeply");
    let mut chain = Vec::new();
    let mut inner = "Node".to_owned();
    let mut inline = inner.clone();
    let mut composition = inner.clone();
    for i in 1..=17 {
        chain.push(format!("#[cxx_instance(H<{inner}>)] type T{i};"));
        inner = format!("T{i}");
        inline = format!("H<{inline}>");
        let constructor = ["CxxVector", "CxxOptional", "UniquePtr", "SharedPtr"][i % 4];
        composition = format!("{constructor}<{composition}>");
        if i >= 16 {
            let expected = if i == 16 { None } else { too_deep };
            check(&chain.join("\n"), expected);
            let reverse: Vec<_> = chain.iter().rev().cloned().collect();
            check(&reverse.join("\n"), expected);
            check(&format!("#[cxx_instance({inline})] type Root;"), expected);
            check(&format!("fn inspect(v: &{composition});"), expected);
            check(
                &format!("#[cxx_instance(H<{composition}>)] type TooDeep;"),
                too_deep,
            );
        }
    }

    let mut tree = String::new();
    let mut child = "Node".to_owned();
    for i in 1..=12 {
        writeln!(tree, "#[cxx_instance(Pair<{child}, {child}>)] type T{i};").unwrap();
        child = format!("T{i}");
    }
    check(&tree, Some("expanded template instance is too large"));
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

const BRIDGE4: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        unsafe extern "C++" {
            include!("demo/types.hpp");

            type Node;

            #[cxx_template]
            type Handle<T>;

            #[cxx_instance(Handle<Node>)]
            type NodeHandle;

            #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
            fn lookup(id: u32) -> Result<SharedPtr<Node>>;
        }
    }
"#;

// The C++ function is called through a pointer with its native return type;
// the codec lowers the result inside the exception guard, and the codec's
// associated types and conversion are checked at compile time.
#[test]
fn test_native_return() {
    let opt = Opt::default();
    let source = BRIDGE4.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    assert!(
        implementation.contains(
            "::demo::Handle< ::demo::Node> (*lookup$)(::std::uint32_t) = ::demo::lookup;",
        )
    );
    assert!(implementation.contains(
        "new (return$) ::std::shared_ptr<::demo::Node>(::demo::NodeCodec::lower(lookup$(id)));",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_same<::demo::NodeCodec::Native, ::demo::Handle< ::demo::Node>>::value, \"Codec::Native must be the native return type\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_same<::demo::NodeCodec::Repr, ::std::shared_ptr<::demo::Node>>::value, \"Codec::Repr must be the bridge return type\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_convertible<decltype(+::demo::NodeCodec::lower), ::std::shared_ptr<::demo::Node> (*)(::demo::Handle< ::demo::Node>)>::value, \"Codec::lower must be Repr(Native)\");",
    ));
    assert!(implementation.contains("#if !defined(__cpp_exceptions) && !defined(_CPPUNWIND)"));
}

const BRIDGE5: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        unsafe extern "C++" {
            include!("demo/types.hpp");

            type Node;

            #[cxx_template]
            type Handle<T>;

            #[cxx_instance(Handle<Node>)]
            type NodeHandle;

            #[cxx_arg(name = "node", native = NodeHandle, via = "demo::NodeCodec")]
            fn save(node: SharedPtr<Node>) -> Result<()>;
        }
    }
"#;

// The native function takes the codec's native type; the shim takes over the
// bridge argument, lifts it, and calls the overload selected by the native
// signature. The codec's types and lift are checked at compile time.
#[test]
fn test_native_arg() {
    let opt = Opt::default();
    let source = BRIDGE5.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    assert!(implementation.contains(
        "static_assert(::std::is_same<::demo::NodeCodec::Native, ::demo::Handle< ::demo::Node>>::value, \"Codec::Native must be the native argument type\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_same<::demo::NodeCodec::Repr, ::std::shared_ptr<::demo::Node>>::value, \"Codec::Repr must be the bridge argument type\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_convertible<decltype(+::demo::NodeCodec::lift), ::demo::Handle< ::demo::Node> (*)(::std::shared_ptr<::demo::Node>)>::value, \"Codec::lift must be Native(Repr)\");",
    ));
    assert!(
        implementation.contains("void (*save$)(::demo::Handle< ::demo::Node>) = ::demo::save;",)
    );
    assert!(
        implementation.contains("::std::shared_ptr<::demo::Node> arg$node(::std::move(*node));",)
    );
    assert!(implementation.contains(
        "::demo::Handle< ::demo::Node> native$node = ::demo::NodeCodec::lift(::std::move(arg$node));",
    ));
    assert!(implementation.contains("save$(::std::move(native$node));"));
    assert!(implementation.contains("#if !defined(__cpp_exceptions) && !defined(_CPPUNWIND)"));
}

const BRIDGE6: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        extern "Rust" {
            type Transform;
            fn call(transform: &Transform, n: i32) -> i32;
        }

        unsafe extern "C++" {
            include!("demo/types.hpp");

            #[cxx_arg(name = "transform", via = "demo::TransformFn")]
            fn install(transform: Box<Transform>) -> Result<()>;
        }
    }
"#;

// A callback argument without `native`: the codec's Native is the native
// parameter type, and the shim takes over the Box, lifts it, and calls the
// native function.
#[test]
fn test_callback_arg() {
    let opt = Opt::default();
    let source = BRIDGE6.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    assert!(implementation.contains(
        "static_assert(::std::is_same<::demo::TransformFn::Repr, ::rust::Box<::demo::Transform>>::value, \"Codec::Repr must be the bridge argument type\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_convertible<decltype(+::demo::TransformFn::lift), ::demo::TransformFn::Native (*)(::rust::Box<::demo::Transform>)>::value, \"Codec::lift must be Native(Repr)\");",
    ));
    assert!(
        implementation
            .contains("void (*install$)(::demo::TransformFn::Native) = ::demo::install;",)
    );
    assert!(implementation.contains(
        "::rust::Box<::demo::Transform> arg$transform = ::rust::Box<::demo::Transform>::from_raw(transform);",
    ));
    assert!(implementation.contains(
        "::demo::TransformFn::Native native$transform = ::demo::TransformFn::lift(::std::move(arg$transform));",
    ));
    assert!(
        implementation
            .contains("install$(::std::forward<::demo::TransformFn::Native>(native$transform));",)
    );
}

const BRIDGE7: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        struct OptInt {
            present: bool,
            value: i32,
        }

        unsafe extern "C++" {
            include!("demo/types.hpp");

            #[cxx_return(via = "demo::OptCodec")]
            #[cxx_arg(name = "value", via = "demo::OptCodec")]
            fn roundtrip(value: OptInt) -> Result<OptInt>;
        }
    }
"#;

// Without `native`, both directions take the native type from the codec:
// Codec::Native is the function pointer's parameter and return type, and the
// shared struct is taken over and lowered by the codec.
#[test]
fn test_native_less_codec() {
    let opt = Opt::default();
    let source = BRIDGE7.parse().unwrap();
    let generated = generate_header_and_cc(source, &opt).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    assert!(implementation.contains(
        "static_assert(::std::is_same<::demo::OptCodec::Repr, ::demo::OptInt>::value, \"Codec::Repr must be the bridge return type\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_convertible<decltype(+::demo::OptCodec::lower), ::demo::OptInt (*)(::demo::OptCodec::Native)>::value, \"Codec::lower must be Repr(Native)\");",
    ));
    assert!(implementation.contains(
        "static_assert(::std::is_convertible<decltype(+::demo::OptCodec::lift), ::demo::OptCodec::Native (*)(::demo::OptInt)>::value, \"Codec::lift must be Native(Repr)\");",
    ));
    assert!(implementation.contains(
        "::demo::OptCodec::Native (*roundtrip$)(::demo::OptCodec::Native) = ::demo::roundtrip;",
    ));
    assert!(implementation.contains("::demo::OptInt arg$value(::std::move(*value));",));
    assert!(implementation.contains(
        "::demo::OptCodec::Native native$value = ::demo::OptCodec::lift(::std::move(arg$value));",
    ));
    assert!(implementation.contains(
        "new (return$) ::demo::OptInt(::demo::OptCodec::lower(roundtrip$(::std::forward<::demo::OptCodec::Native>(native$value))));",
    ));
}

const CODEC_VIA: &str = r#"
    #[cxx::bridge(namespace = "api")]
    mod ffi {
        unsafe extern "C++" {
            type Item;
            type Node;
            type Key;

            #[cxx_return(via = rust::codec::OptionalOwned<Item>)]
            fn get_item() -> Result<UniquePtr<Item>>;

            #[cxx_arg(name = "item", via = rust::codec::OptionalOwned<Item>)]
            fn set_item(item: UniquePtr<Item>) -> Result<()>;

            #[cxx_return(via = rust::codec::UniqueValue<CxxOptional<Item>>)]
            fn whole_optional() -> Result<UniquePtr<CxxOptional<Item>>>;

            #[cxx_return(via = rust::codec::UniqueValue<CxxVector<CxxOptional<Item>>>)]
            fn contents() -> Result<UniquePtr<CxxVector<CxxOptional<Item>>>>;

            #[cxx_return(via = rust::codec::Optional<
                rust::codec::Vector<rust::codec::Identity<i32>>
            >)]
            fn numbers() -> Result<Option<Vec<i32>>>;

            #[cxx_return(via = demo::MyCodec<Node>)]
            fn node() -> Result<SharedPtr<Node>>;

            #[cxx_arg(name = "value", via = demo::MyScopedCodec<Key>, scoped)]
            fn lookup(value: String) -> Result<i32>;

            #[cxx_arg(name = values, via = rust::codec::Vector<demo::Scalar<i32>>)]
            #[cxx_return(via = demo::MyContainerCodec<rust::codec::Identity<i32>>)]
            fn convert(values: Vec<i32>) -> Result<Vec<i32>>;
        }
    }
"#;

#[test]
fn codec_via_open_templates() {
    let generate =
        |src: &str| generate_header_and_cc(src.parse().unwrap(), &Opt::default()).unwrap();
    let generated = generate(CODEC_VIA);
    let cc = str::from_utf8(&generated.implementation).unwrap();
    let compact = cc.replace("< ", "<");
    for expected in [
        "::rust::codec::OptionalOwned<::api::Item>::Repr, ::std::unique_ptr<::api::Item>>",
        "::rust::codec::UniqueValue<::std::optional<::api::Item>>::Repr, ::std::unique_ptr<::std::optional<::api::Item>>>",
        "::rust::codec::OptionalOwned<::api::Item>::lower(get_item$())",
        "::rust::codec::OptionalOwned<::api::Item>::lift(::std::move(arg$item))",
        "::rust::codec::UniqueValue<::std::vector<::std::optional<::api::Item>>>::lower(contents$())",
        "::rust::codec::Optional<::rust::codec::Vector<::rust::codec::Identity<::std::int32_t>>>::lower(numbers$())",
        "::demo::MyCodec<::api::Node>::lower(node$())",
        "decltype(+::demo::MyCodec<::api::Node>::lower), ::std::shared_ptr<::api::Node> (*)(::demo::MyCodec<::api::Node>::Native)",
        "::demo::MyScopedCodec<::api::Key>::prepare(::std::move(arg$value))",
        "::demo::MyScopedCodec<::api::Key>::view(storage$value)",
        "::rust::codec::Vector<::demo::Scalar<::std::int32_t>>::lift(::std::move(arg$values))",
        "::demo::MyContainerCodec<::rust::codec::Identity<::std::int32_t>>::lower(convert$(",
    ] {
        assert!(compact.contains(expected), "{expected}");
    }

    assert!(!compact.contains("::demo::MyCodec<::api::Node>::lift"));
    assert!(!compact.contains("::demo::Scalar<::std::int32_t>::lower"));

    // Changing only the codec namespace must preserve the ABI, signature
    // checks, exception guards and conversions in both directions.
    let custom = generate(&CODEC_VIA.replace("rust::codec::", "vendor::"));
    assert_eq!(generated.header, custom.header);
    let include = "#include \"rust/cxx_codec.h\"\n";
    assert_eq!(cc.matches(include).count(), 1);
    assert!(
        !str::from_utf8(&generated.header)
            .unwrap()
            .contains("cxx_codec.h")
    );
    assert_eq!(
        cc.replace(include, "")
            .replace("::rust::codec::", "::vendor::"),
        str::from_utf8(&custom.implementation).unwrap(),
    );
}

#[test]
fn codec_via_bridge_names_without_extra_operations() {
    fn symbols(code: &str) -> &str {
        code.split_once("extern \"C\" {").unwrap().1
    }

    let items = r#"
        #[namespace = "domain::v1"] #[cxx_name = "Record"] type Local;
        #[namespace = "other"] #[rust_name = "Alias"] type Token = crate::Token;
        #[namespace = "library"] #[cxx_name = "Boxed"]
        #[cxx_template] type Wrapper<T>;
        #[cxx_instance(Wrapper<Local>)] type Instance;

        #[cxx_return(via = demo::Encode<Instance, Alias, CxxVector<CxxOptional<CxxString>>>)]
        fn encode() -> Result<i32>;
    "#;
    let generated = generate_items(items).unwrap();
    let cc = str::from_utf8(&generated.implementation)
        .unwrap()
        .replace("< ", "<");
    let codec = "::demo::Encode<::library::Boxed<::domain::v1::Record>, ::other::Token, ::std::vector<::std::optional<::std::string>>>";
    assert!(cc.contains(&format!("{codec}::lower(encode$())")));

    // The implementation needs <optional>, but the ABI and all emitted
    // operations must be identical to those with a plain codec alias.
    assert!(cc.contains("#include <optional>"));
    let legacy = generate_items(&items.replace(
        "demo::Encode<Instance, Alias, CxxVector<CxxOptional<CxxString>>>",
        "demo::Legacy",
    ))
    .unwrap();
    assert_eq!(generated.header, legacy.header);
    assert_eq!(
        symbols(&cc).replace(codec, "::demo::Legacy"),
        symbols(str::from_utf8(&legacy.implementation).unwrap()),
    );
}

#[test]
fn codec_via_nested_header() {
    // The only built-in adapter here is an argument of a downstream codec.
    let decl = "#[cxx_return(via = demo::Wrap<rust::codec::Identity<i32>>)] fn f() -> Result<i32>;";
    for prefix in ["", r#"include!("rust/cxx_codec.h");"#] {
        let generated = generate_items(&format!("{prefix} {decl}")).unwrap();
        let cc = str::from_utf8(&generated.implementation).unwrap();
        assert_eq!(cc.matches("#include \"rust/cxx_codec.h\"").count(), 1);
    }
}

#[test]
fn codec_via_legacy_paths() {
    for (bridge, path) in [
        (BRIDGE4, "demo::NodeCodec"),
        (BRIDGE5, "demo::NodeCodec"),
        (BRIDGE6, "demo::TransformFn"),
        (BRIDGE7, "demo::OptCodec"),
    ] {
        let bare = bridge.replace(&format!("\"{path}\""), path);
        assert_ne!(bare, bridge);
        let quoted = generate_header_and_cc(bridge.parse().unwrap(), &Opt::default()).unwrap();
        let unquoted = generate_header_and_cc(bare.parse().unwrap(), &Opt::default()).unwrap();
        assert_eq!(quoted.header, unquoted.header);
        assert_eq!(quoted.implementation, unquoted.implementation);
    }

    // An explicit native type still selects the overload. Only the converter
    // changes when the old C++ alias is replaced by its template-id.
    for bridge in [BRIDGE4, BRIDGE5] {
        let src = bridge.replace(r#""demo::NodeCodec""#, "demo::Adapter<Node>");
        let generated = generate_header_and_cc(src.parse().unwrap(), &Opt::default()).unwrap();
        let cc = str::from_utf8(&generated.implementation)
            .unwrap()
            .replace("< ", "<");
        assert!(cc.contains("::demo::Adapter<::demo::Node>::Native, ::demo::Handle<::demo::Node>"));
    }
}

#[test]
fn codec_via_scoped_storage_order() {
    let generated = generate_items(
        r"
        type Key;
        type Item;
        #[cxx_arg(name = left, via = demo::View<Key>, scoped)]
        #[cxx_arg(name = item, via = rust::codec::OptionalOwned<Item>)]
        #[cxx_arg(name = right, via = demo::View<CxxString>, scoped)]
        #[cxx_return(via = rust::codec::Identity<i32>)]
        fn lookup(left: String, item: UniquePtr<Item>, right: String) -> Result<i32>;
    ",
    )
    .unwrap();
    let cc = str::from_utf8(&generated.implementation)
        .unwrap()
        .replace("< ", "<");
    let mut rest = cc.as_str();
    for step in [
        "::rust::behavior::trycatch(",
        "auto scoped$result = [&]()",
        "arg$left(",
        "arg$item(",
        "arg$right(",
        "::demo::View<::Key>::prepare(::std::move(arg$left))",
        "::rust::codec::OptionalOwned<::Item>::lift(::std::move(arg$item))",
        "::demo::View<::std::string>::prepare(::std::move(arg$right))",
        "::demo::View<::Key>::view(storage$left)",
        "::demo::View<::std::string>::view(storage$right)",
        "::rust::codec::Identity<::std::int32_t>::lower(lookup$(",
        "}();",
        "::std::int32_t(::std::move(scoped$result));",
    ] {
        rest = rest
            .split_once(step)
            .unwrap_or_else(|| panic!("missing or out of order: {step}"))
            .1;
    }
}

#[test]
fn codec_via_diagnostics_match_macro() {
    for (source, snapshot) in [
        (
            include_str!("ui/codec_via_invalid.rs"),
            include_str!("ui/codec_via_invalid.stderr"),
        ),
        (
            include_str!("ui/codec_via_injection.rs"),
            include_str!("ui/codec_via_injection.stderr"),
        ),
        (
            include_str!("ui/codec_via_expansion.rs"),
            include_str!("ui/codec_via_expansion.stderr"),
        ),
        (
            include_str!("ui/codec_via_scoped_escape.rs"),
            include_str!("ui/codec_via_scoped_escape.stderr"),
        ),
    ] {
        let Err(errors) = generate_header_and_cc(source.parse().unwrap(), &Opt::default()) else {
            panic!("accepted {source}");
        };
        let actual: Vec<_> = errors.into_iter().map(|e| e.to_string()).collect();
        let expected: Vec<_> = snapshot
            .lines()
            .filter_map(|s| s.strip_prefix("error: "))
            .collect();
        assert_eq!(actual, expected, "{source}");
    }
}

#[test]
fn codec_via_expansion_limits() {
    // D15 has depth 15. T11 expands to 4095 nodes. One more layer is legal
    // for both, and the UI test checks the next layer in each direction.
    let boundary = include_str!("ui/codec_via_expansion.rs")
        .replace("demo::Outer<demo::Inner<D15>>", "demo::Inner<D15>")
        .replace("demo::Outer<demo::Inner<T11>>", "demo::Inner<T11>");
    generate_header_and_cc(boundary.parse().unwrap(), &Opt::default()).unwrap();

    // Exercise the parser's own limits before resolving named instances.
    let deep = format!("{}i32{}", "demo::Layer<".repeat(17), ">".repeat(17));
    let wide = format!("demo::Many<{}>", "i32,".repeat(4096));
    for (via, message) in [
        (deep, "template instance is nested too deeply"),
        (wide, "expanded template instance is too large"),
    ] {
        let decl = format!("#[cxx_return(via = {via})] fn f() -> Result<i32>;");
        let Err(error) = generate_items(&decl) else {
            panic!("expected {message}");
        };
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn codec_via_requires_closed_native_arguments() {
    for (via, message) in [
        ("demo::Empty<>", "expected a codec template argument"),
        ("demo::Wrap<&i32>", "expected identifier"),
        ("demo::Wrap<3>", "integer arguments require an array extent"),
        (
            "demo::Wrap<Unknown<i32>>",
            "`Unknown` is not declared as a template",
        ),
        (
            "demo::Wrap<demo::Inner<CxxVector<Alias>>>",
            "codec template arguments cannot erase a borrowed lifetime",
        ),
    ] {
        let decl = format!(
            "type Alias = crate::Wrapper<&'static str>; #[cxx_return(via = {via})] fn f() -> Result<i32>;"
        );
        let Err(error) = generate_items(&decl) else {
            panic!("accepted {via}");
        };
        assert!(error.to_string().contains(message), "{via}: {error}");
    }
}

const BRIDGE_OPTIONAL: &str = r#"
    #[cxx::bridge(namespace = "demo")]
    mod ffi {
        unsafe extern "C++" {
            include!("demo/types.hpp");

            type Node;

            fn scalar(opt: &CxxOptional<i32>) -> bool;
            fn text(opt: &CxxOptional<CxxString>) -> bool;
            fn node(opt: &CxxOptional<Node>) -> bool;
        }
    }
"#;

#[test]
fn test_cxx_optional() {
    let generated =
        generate_header_and_cc(BRIDGE_OPTIONAL.parse().unwrap(), &Opt::default()).unwrap();
    let header = str::from_utf8(&generated.header).unwrap();
    let implementation = str::from_utf8(&generated.implementation).unwrap();

    // CxxOptional uses the optional header only when requested and keeps the
    // extension header check and C++17 guard in both generated files.
    for output in [header, implementation] {
        assert!(output.contains("#include \"rust/cxx.h\""));
        assert!(output.contains("CXXBRIDGE1_EXTENSIONS_VERSION"));
        assert!(output.contains("#include <optional>"));
        assert!(output.contains("CxxOptional<T> requires C++17 or later"));
    }
    assert!(implementation.contains("::std::optional<::std::int32_t>"));
    assert!(implementation.contains("::std::optional<::std::string>"));
    assert!(implementation.contains("::std::optional<::demo::Node>"));
    // The operation is emitted for the local opaque element; standard
    // elements use the shared runtime operations and emit none per bridge.
    assert!(implementation.contains("cxxbridge1$ext$2$std$optional$demo$Node$has_value("));
    assert!(implementation.contains("cxxbridge1$ext$2$std$optional$demo$Node$get("));
    assert!(!implementation.contains("cxxbridge1$ext$2$std$optional$i32$has_value("));
    assert!(!implementation.contains("cxxbridge1$ext$2$std$optional$string$has_value("));
}

#[test]
fn test_cxx_optional_mixing_rejected() {
    let source = indoc::indoc! {r#"
        #[cxx::bridge(namespace = "demo")]
        mod ffi {
            unsafe extern "C++" {
                include!("demo/types.hpp");
                type Node;
                #[namespace = "std"]
                #[cxx_template]
                type optional<T>;
                #[cxx_instance(optional<Node>)]
                type NamedOpt;
                fn named(opt: &NamedOpt);
                fn builtin(opt: &CxxOptional<Node>);
            }
        }
    "#};
    let Err(err) = generate_header_and_cc(source.parse().unwrap(), &Opt::default()) else {
        panic!("accepted two spellings of the same native optional");
    };
    assert!(
        err.to_string()
            .contains("refer to the same native type; use one spelling"),
        "{err}",
    );
}

#[test]
fn test_cxx_optional_absent_from_old_bridge() {
    let source = BRIDGE0.parse().unwrap();
    let generated = generate_header_and_cc(source, &Opt::default()).unwrap();
    let output = str::from_utf8(&generated.implementation).unwrap();
    assert!(!output.contains("#include <optional>"));
}

#[test]
fn test_cxx_optional_separate_ownership() {
    let generate = |source: &str| {
        let generated = generate_header_and_cc(source.parse().unwrap(), &Opt::default()).unwrap();
        String::from_utf8(generated.implementation).unwrap()
    };
    let drop_symbol = "cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$demo$Node$drop(";
    assert!(!generate(BRIDGE_OPTIONAL).contains(drop_symbol));
    let owned = generate(&BRIDGE_OPTIONAL.replace(
        "fn node(opt: &CxxOptional<Node>) -> bool;",
        "fn make() -> Result<UniquePtr<CxxOptional<Node>>>;",
    ));
    assert_eq!(owned.matches(drop_symbol).count(), 1);
    assert!(owned.contains("cxxbridge1$ext$2$std$optional$demo$Node$get("));
    assert!(
        !owned.contains("cxxbridge1$unique_ptr$cxxbridge1$ext$2$std$optional$demo$Node$uninit")
    );
}

#[test]
fn test_optional_cfg_namespaces_and_legacy_name() {
    let source = r#"
        #[cxx::bridge]
        mod ffi {
            unsafe extern "C++" {
                #[namespace = "a"]
                #[cxx_name = "Node"]
                type First;
                #[namespace = "b"]
                #[cxx_name = "Node"]
                type Second;
                #[cfg(cxx_templates)]
                fn inspect(a: &CxxOptional<First>, b: &CxxOptional<Second>);
            }
        }
    "#;
    for enabled in [false, true] {
        let mut opt = Opt::default();
        opt.cfg_evaluator = Box::new(TemplateCfg(enabled));
        let generated = generate_header_and_cc(source.parse().unwrap(), &opt).unwrap();
        for output in [&generated.header, &generated.implementation] {
            let output = str::from_utf8(output).unwrap();
            assert_eq!(output.contains("CXXBRIDGE1_EXTENSIONS_VERSION"), enabled);
        }
        let cc = str::from_utf8(&generated.implementation).unwrap();
        assert_eq!(cc.contains("#include <optional>"), enabled);
        assert_eq!(cc.contains("$optional$a$Node$get("), enabled);
        assert_eq!(cc.contains("$optional$b$Node$get("), enabled);
    }
    let legacy = r#"
        #[cxx::bridge]
        mod ffi {
            unsafe extern "C++" {
                type CxxOptional;
                fn observe(x: &CxxOptional);
            }
        }
    "#;
    let generated = generate_header_and_cc(legacy.parse().unwrap(), &Opt::default()).unwrap();
    let cc = str::from_utf8(&generated.implementation).unwrap();
    assert!(cc.contains("::CxxOptional const &"));
    assert!(!cc.contains("#include <optional>"));
}

#[test]
fn native_identity_uses_qualified_names_and_ordered_arguments() {
    let bridge = |arg: &str| {
        let input = format!(
            r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{
            #[namespace = "std"] #[cxx_template] type vector<T>;
            #[cxx_template] type Holder<T, U>;
            #[cxx_instance(Holder<CxxVector<CxxOptional<i32>>, CxxString>)] type First;
            #[cxx_instance(Holder<{arg}>)] type Second;
            fn get(v: &First);
        }} }}"#
        );
        generate_header_and_cc(input.parse().unwrap(), &Opt::default())
    };
    let Err(err) = bridge("vector<CxxOptional<i32>>, CxxString") else {
        panic!("a different spelling of the same nested type was accepted");
    };
    assert!(err.to_string().contains("already named `First`"), "{err}");
    let generated = bridge("CxxString, vector<CxxOptional<i32>>").unwrap();
    let cc = str::from_utf8(&generated.implementation).unwrap();
    assert!(
        cc.contains("::Holder< ::std::vector< ::std::optional< ::std::int32_t>>, ::std::string>")
    );
    // The other standard includes are supplied by rust/cxx.h.
    assert!(cc.contains("#include <optional>"));
    assert!(cc.contains(r#"#include "rust/cxx.h""#));
}

#[test]
fn recursive_projection_does_not_request_ownership() {
    let input = r#"#[cxx::bridge] mod ffi { unsafe extern "C++" {
        type Node;
        fn a(v: &CxxVector<CxxOptional<Node>>);
        fn b(v: &CxxOptional<CxxVector<CxxOptional<Node>>>);
        fn c(v: &CxxOptional<CxxVector<Node>>);
        fn d(v: &CxxOptional<UniquePtr<Node>>);
        fn e(v: &CxxVector<SharedPtr<Node>>);
        fn f(v: &CxxVector<WeakPtr<Node>>);
        fn g(v: &CxxVector<UniquePtr<Node>>);
    }}"#;
    let generated = generate_header_and_cc(input.parse().unwrap(), &Opt::default()).unwrap();
    let cc = str::from_utf8(&generated.implementation).unwrap();
    assert_eq!(cc.matches("$at(").count(), 5);
    assert_eq!(cc.matches("$size(").count(), 5);
    assert_eq!(cc.matches("$has_value(").count(), 4);
    assert_eq!(cc.matches("$read(").count(), 3);
    assert_eq!(cc.matches("return ptr.get();").count(), 2);
    assert_eq!(cc.matches("return ptr.expired();").count(), 1);
    for absent in [
        "$new(",
        "::new (",
        "::std::move(",
        "$reserve(",
        "$try_reserve(",
        "$push_back(",
        "$pop_back(",
        "$drop(",
        "$release(",
        "$clone(",
        "$raw(",
        "$null(",
    ] {
        assert!(!cc.contains(absent), "unexpected {absent}");
    }
}

#[test]
fn one_provider_for_each_recursive_operation() {
    let generate = |source: &str| generate_header_and_cc(source.parse().unwrap(), &Opt::default());
    let owner = generate(include_str!("../consumer/owner/src/lib.rs")).unwrap();
    let importer = generate(include_str!("../consumer/src/reuse.rs")).unwrap();
    let definitions = str::from_utf8(&owner.implementation).unwrap();
    let uses = str::from_utf8(&importer.implementation).unwrap();
    assert_eq!(definitions.matches("$read_vector$").count(), 9);
    assert_eq!(definitions.matches("$read(").count(), 1);
    assert_eq!(definitions.matches("$measure(").count(), 4);
    assert_eq!(definitions.matches("$project(").count(), 4);
    assert_eq!(definitions.matches("$lookup(").count(), 1);
    for absent in [
        "$read_vector$",
        "$read(",
        "$has_value(",
        "$measure(",
        "$project(",
        "$lookup(",
        "$drop(",
        "$clone(",
        "$new(",
        "$reserve(",
        "$try_reserve(",
        "$push_back(",
        "$pop_back(",
        "$release(",
        "$raw(",
        "$null(",
    ] {
        assert!(!uses.contains(absent), "consumer emitted {absent}");
    }
    assert!(uses.contains("::composition::Entry< ::composition::Item>"));
    for (body, message) in [
        (
            "impl CxxVector<CxxOptional<i32>> {} impl CxxVector<CxxOptional<i32>> {}",
            "duplicate explicit",
        ),
        (
            "#[cxx_reuse(a)] impl CxxVector<CxxOptional<i32>> {} #[cxx_reuse(b)] impl CxxOptional<CxxVector<CxxOptional<i32>>> {}",
            "conflicting providers",
        ),
        (
            "#[cxx_reuse(a)] impl CxxOptional<CxxVector<CxxOptional<i32>>> {} impl CxxVector<CxxOptional<i32>> {}",
            "both imported and defined",
        ),
    ] {
        let src = format!("#[cxx::bridge] mod ffi {{ {body} }}");
        let Err(error) = generate(&src) else {
            panic!("accepted {src}")
        };
        assert!(error.to_string().contains(message), "{error}");
    }
}

#[test]
fn conditional_legacy_vector_and_nested_reads() {
    let source = r#"#[cxx::bridge] mod ffi { unsafe extern "C++" {
        type Node;
        #[cfg(cxx_templates)] fn direct(v: &CxxVector<Node>);
        #[cfg(cxx_templates)] fn owned() -> UniquePtr<Node>;
        fn pointers(v: &CxxVector<UniquePtr<Node>>);
        fn nested(v: &CxxOptional<CxxVector<Node>>);
    }}"#;
    for enabled in [false, true] {
        let mut opt = Opt::default();
        opt.cfg_evaluator = Box::new(TemplateCfg(enabled));
        let generated = generate_header_and_cc(source.parse().unwrap(), &opt).unwrap();
        let cc = str::from_utf8(&generated.implementation).unwrap();
        assert_eq!(cc.contains("$reserve("), enabled);
        assert_eq!(cc.contains("$read_vector$Node$size("), !enabled);
        assert_eq!(cc.contains("cxxbridge1$unique_ptr$Node$drop("), enabled);
        assert_eq!(cc.matches("$read(").count(), 1);
        assert_eq!(cc.matches("$size(").count(), 2);
    }
}

#[test]
fn recursive_pointer_operations_use_the_same_native_identity() {
    let source = include_str!("../consumer/src/composition.rs");
    let generated = generate_header_and_cc(source.parse().unwrap(), &Opt::default()).unwrap();
    let cc = str::from_utf8(&generated.implementation).unwrap();
    assert!(cc.contains("::std::vector<::std::optional<::std::shared_ptr<::nesting::Anchor>>>"));
    assert!(cc.contains("::std::unique_ptr<::std::optional<::std::vector<::std::int32_t>>>"));
    assert!(cc.contains("::std::vector<::nesting::Wrapper< ::std::optional< ::std::int32_t>>>"));
    assert!(!cc.contains("$reserve("));
    for op in ["shared_ptr", "weak_ptr"] {
        let prefix = format!("cxxbridge1${op}$cxxbridge1$ext$2$std$vector$cxxbridge1$t$");
        assert!(
            cc.lines()
                .any(|s| s.contains(&prefix) && s.contains("$drop("))
        );
    }
}

#[test]
fn explicit_reserve_is_independent_of_readers() {
    let input = r#"#[cxx::bridge] mod ffi {
        unsafe extern "C++" { type T; fn inspect(v: &CxxVector<CxxOptional<T>>); }
        #[cfg(cxx_templates)] #[cxx_reserve] impl CxxVector<CxxOptional<T>> {}
    }"#;
    for enabled in [false, true] {
        let mut opt = Opt::default();
        opt.cfg_evaluator = Box::new(TemplateCfg(enabled));
        let generated = generate_header_and_cc(input.parse().unwrap(), &opt).unwrap();
        let cc = str::from_utf8(&generated.implementation).unwrap();
        assert_eq!(cc.contains("$try_reserve("), enabled);
        assert_eq!(cc.matches("$at(").count(), 1);
        assert!(!cc.contains("$new("));
        assert!(!cc.contains("$drop("));
    }
}

#[test]
fn downstream_template_is_both_container_and_element() {
    let source = include_str!("../consumer/src/window.rs");
    let generate = |source: &str| generate_header_and_cc(source.parse().unwrap(), &Opt::default());
    let generated = generate(source).unwrap();
    let cc = str::from_utf8(&generated.implementation).unwrap();
    let shelf = concat!(
        "::std::vector<::std::optional<::extension_test::Window< ",
        "::extension_test::Window< ::std::vector< ::std::optional< ::extension_test::Cell>>>>>>",
    );
    assert!(cc.contains(&format!("::std::unique_ptr<{shelf}>")));
    assert_eq!(cc.matches("= ::extension_test::selected;").count(), 2);
    assert_eq!(cc.matches("$at(").count(), 2);
    assert_eq!(cc.matches("$has_value(").count(), 2);
    assert_eq!(cc.matches("$drop(").count(), 1);
    for absent in ["$reserve(", "$try_reserve(", "$push_back(", "Page", "Book"] {
        assert!(!cc.contains(absent), "unexpected {absent}");
    }

    let duplicate = source.replace(
        "type Book;",
        "type Book;
         #[cxx_instance(Window<Window<CxxVector<CxxOptional<Cell>>>>)]
         type AnotherBook;",
    );
    let Err(error) = generate(&duplicate) else {
        panic!("accepted a second name for Window<Page>");
    };
    assert!(
        error.to_string().contains("already named `Book`"),
        "{error}"
    );
}

#[test]
fn map_capabilities_and_identity() {
    let bridge = |items: &str| {
        let src =
            format!(r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{ type X; {items} }} }}"#);
        generate_header_and_cc(src.parse().unwrap(), &Opt::default())
    };
    let code = bridge("fn view(v: CxxRef<CxxMap<i32, X>>);").unwrap();
    let code = str::from_utf8(&code.implementation).unwrap();
    assert!(code.contains("::std::map<::std::int32_t, ::X> const &"));
    assert!(!code.contains("$measure("));
    let code = bridge(
        "fn read(x: &CxxMap<i32, X>, y: &CxxMap<X,i32>, z: &CxxMap<X,i32>, r: &BTreeMap<i32,i32>);",
    )
    .unwrap();
    let code = str::from_utf8(&code.implementation).unwrap();
    assert_eq!(code.matches("$measure(").count(), 2);
    assert!(!code.contains("$lookup("));
    assert!(!code.contains("$get("));
    assert!(!code.contains("$drop("));
    let imported = include_str!("../consumer/src/reuse.rs");
    let code = generate_header_and_cc(imported.parse().unwrap(), &Opt::default()).unwrap();
    let code = str::from_utf8(&code.implementation).unwrap();
    assert!(!code.contains("$measure("));
    assert!(!code.contains("$lookup("));
    for (item, msg) in [
        ("fn f(m: CxxMap<i32,i32>);", "by value"),
        ("fn f(m: &mut HashMap<i32,i32>);", "shared borrow"),
        ("fn f(m: &CxxMap<i32, CxxMut<X>>);", "addressable"),
        ("fn f(m: &CxxMap<i32>);", "2 type argument"),
        ("fn f(m: Option<CxxMap<i32,i32>>);", "owned bridge value"),
        (
            "type Y<'a>; fn f<'a>(m: &CxxMap<i32,CxxOptional<Y<'a>>>);",
            "borrowed lifetime",
        ),
        (
            r#"#[namespace = "std"] #[cxx_template] type map<A,B>;
           #[cxx_instance(map<i32,i32>)] type Alias; fn f(m: &CxxMap<i32,i32>);"#,
            "one spelling",
        ),
    ] {
        let Err(error) = bridge(item) else {
            panic!("accepted {item}")
        };
        assert!(error.to_string().contains(msg), "{item} -- {error}");
    }
}

#[test]
fn array_extents_and_variadic_arguments_have_distinct_identities() {
    let generate = |items: &str| {
        let src = format!(r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{ {items} }} }}"#);
        generate_header_and_cc(src.parse().unwrap(), &Opt::default())
    };
    let code = generate("fn f(x: &CxxTuple<CxxArray<i32,0>, CxxArray<i32,2>, CxxArray<i32,0x2>, CxxVariant<i32,i32>>);").unwrap();
    let code = str::from_utf8(&code.implementation).unwrap();
    assert_eq!(code.matches("$measure(").count(), 4);
    assert_eq!(code.matches("$extent$2$measure(").count(), 1);
    assert!(code.contains("::std::get_if<1>(v)"));
    assert!(!code.contains("$visit("));
    let wrapped = generate(
        "#[cxx_template] type Wrap<T>; #[cxx_instance(Wrap<CxxVariant<CxxSet<i32>,i32>>)] type X;",
    )
    .unwrap();
    for output in [&wrapped.header, &wrapped.implementation] {
        let output = str::from_utf8(output).unwrap();
        assert!(output.contains("#include <variant>"));
        assert!(output.contains("#include <set>"));
        assert!(!output.contains("$measure("));
    }
    for (decl, err) in [
        ("fn f(x: &CxxArray<i32, i32>);", "literal CxxArray extent"),
        ("fn f(x: &CxxArray<i32, 1u8>);", "usize literal"),
        ("fn f(x: &CxxVariant<>);", "1 type argument"),
        ("fn f(x: &CxxTuple<i32, &i32>);", "addressable"),
        ("fn f(x: &(i32, &i32));", "Rust object"),
        (
            "#[cxx_template] type Wrap<T>; #[cxx_instance(Wrap<CxxArray<i32, 2>>)] type A; #[cxx_instance(Wrap<CxxArray<i32, 0x2>>)] type B;",
            "already named",
        ),
    ] {
        let Err(error) = generate(decl) else {
            panic!("accepted {decl}")
        };
        assert!(error.to_string().contains(err), "{decl} -- {error}");
    }
}

#[test]
fn business_results_are_distinct_from_exception_returns() {
    let generate = |items: &str| {
        let src = format!(r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{ {items} }} }}"#);
        generate_header_and_cc(src.parse().unwrap(), &Opt::default())
    };
    let output = generate(
        "fn status(v: Result<(), Arc<i32>>) -> Result<Result<(), Arc<i32>>>;
         fn legacy() -> Result<i32>;",
    )
    .unwrap();
    let code = str::from_utf8(&output.implementation).unwrap();
    assert!(code.contains("::rust::Result<::rust::Unit, ::rust::Arc<::std::int32_t>>"));
    assert!(code.contains("::std::int32_t (*legacy$)()"));
    assert!(!code.contains("#include <expected>"));
    for (item, message) in [
        ("fn f(v: Result<i32>);", "2 type argument"),
        ("fn f(v: Result<i32,i32,u8>);", "2 type argument"),
        ("fn f(v: &Result<i32,i32>);", "by-value bridge boundary"),
        ("fn f(v: &Arc<i32>);", "by-value bridge boundary"),
        ("fn f(v: *const Weak<i32>);", "by-value bridge boundary"),
        ("fn f(v: Arc<CxxString>);", "Rust object"),
        ("fn f(v: Weak<&i32>);", "Rust object"),
        ("fn f(v: Result<&i32, i32>);", "owned bridge value"),
        ("fn f(v: Result<i32, CxxList<i32>>);", "owned bridge value"),
        ("fn f(v: &CxxList<Arc<i32>>);", "addressable"),
        ("fn f(v: &CxxExpected<(), i32>);", "addressable"),
        ("fn f(v: &CxxExpected<i32>);", "2 type argument"),
        ("fn f(v: &LinkedList<CxxDeque<i32>>);", "Rust object"),
        ("fn f(v: &mut VecDeque<i32>);", "shared borrow"),
    ] {
        let Err(error) = generate(item) else {
            panic!("accepted {item}")
        };
        assert!(error.to_string().contains(message), "{item} -- {error}");
    }
}

fn generate_items(items: &str) -> Result<cxx_gen::GeneratedCode, cxx_gen::Error> {
    let src = format!(r#"#[cxx::bridge] mod ffi {{ unsafe extern "C++" {{ {items} }} }}"#);
    generate_header_and_cc(src.parse().unwrap(), &Opt::default())
}

#[test]
fn result_payloads_and_arc_targets_are_checked_recursively() {
    for item in [
        "fn f(x: Result<Arc<u8>, u8>);",
        "fn f(x: Result<Arc<u8>, Weak<u8>>) -> Result<(), String>;",
        "fn f(x: Option<Result<Vec<u8>, Arc<i64>>>);",
        r#"#[cxx_name = "Item"] type Local = crate::Item; fn f(x: Arc<Local>) -> Option<Weak<Local>>;"#,
    ] {
        generate_items(item).unwrap_or_else(|error| panic!("{item} -- {error}"));
    }
    for (item, message) in [
        (
            "fn f() -> Result<i32, E, F>;",
            "expected 2 type argument(s) for Result",
        ),
        (
            "fn f(x: Result<Arc<CxxString>, u8>);",
            "expected a Rust object without a borrowed lifetime",
        ),
        (
            "type Native; fn f(x: Arc<Native>);",
            "expected a Rust object without a borrowed lifetime",
        ),
        (
            "#[cxx_template] type H<T>; #[cxx_instance(H<i32>)] type X = crate::X; fn f(x: Arc<X>);",
            "expected a Rust object without a borrowed lifetime",
        ),
        (
            "type View<'a> = crate::View<'a>; fn f(x: Weak<View>);",
            "expected a Rust object without a borrowed lifetime",
        ),
        (
            "type View = crate::View<'static>; fn f(x: Option<Arc<View>>);",
            "expected a Rust object without a borrowed lifetime",
        ),
        (
            "type Item = crate::Item; fn f(x: &VecDeque<Item>);",
            "expected a Rust object without a borrowed lifetime",
        ),
        (
            "fn f(x: Option<Result<&i32, i32>>);",
            "unsupported Result payload; expected an owned bridge value",
        ),
        (
            "unsafe fn f(x: *const Result<Arc<u8>, u8>);",
            "Rust value carriers require a by-value bridge boundary",
        ),
    ] {
        let Err(error) = generate_items(item) else {
            panic!("accepted {item}")
        };
        assert!(error.to_string().contains(message), "{item} -- {error}");
    }
}

#[test]
fn result_payloads_cannot_spell_const_values() {
    // Neither Rust type syntax nor a C++ identifier can express a cv-qualifier.
    for item in [
        "fn f(x: Result<const i32, u8>);",
        "fn f(x: Result<u8, const i32>);",
        r#"#[cxx_name = "const int"] type ConstInt; fn f(x: Result<ConstInt, u8>);"#,
    ] {
        assert!(generate_items(item).is_err(), "accepted {item}");
    }
    // An opaque alias and a pointer to const are not owned value payloads.
    for item in [
        "type ConstInt = crate::ConstInt; fn f(x: Result<ConstInt, u8>);",
        "unsafe fn f(x: Result<*const i32, u8>);",
        "unsafe fn f(x: Result<u8, *const i32>);",
    ] {
        let Err(error) = generate_items(item) else {
            panic!("accepted {item}")
        };
        assert!(
            error
                .to_string()
                .contains("unsupported Result payload; expected an owned bridge value"),
            "{item} -- {error}"
        );
    }
}

#[test]
fn named_and_builtin_constructors_share_recursive_identity() {
    for (namespace, name, args, builtin) in [
        ("rust", "Arc", "u8", "Arc<u8>"),
        ("rust", "Weak", "u8", "Weak<u8>"),
        ("rust", "Option", "u8", "Option<u8>"),
        ("rust", "Result", "u8,u8", "Result<u8,u8>"),
        ("rust", "LinkedList", "u8", "&LinkedList<u8>"),
        ("rust", "VecDeque", "u8", "&VecDeque<u8>"),
        ("std", "list", "u8", "&CxxList<u8>"),
        ("std", "deque", "u8", "&CxxDeque<u8>"),
        ("std", "expected", "u8,u8", "&CxxExpected<u8,u8>"),
    ] {
        let params = if args.contains(',') { "T,U" } else { "T" };
        let item = format!(
            r#"#[namespace = "{namespace}"] #[cxx_name = "{name}"]
            #[cxx_template] type Native<{params}>;
            #[cxx_instance(Native<{args}>)] type Alias;
            fn f(x: {builtin});"#
        );
        let Err(error) = generate_items(&item) else {
            panic!("accepted {item}")
        };
        assert!(
            error
                .to_string()
                .contains("same native type; use one spelling"),
            "{item} -- {error}"
        );
    }
    let nested = r#"
        #[namespace = "rust"] #[cxx_name = "Result"] #[cxx_template] type R<T,E>;
        #[namespace = "rust"] #[cxx_name = "Arc"] #[cxx_template] type A<T>;
        #[namespace = "rust"] #[cxx_name = "Vec"] #[cxx_template] type V<T>;
        #[cxx_instance(R<A<u8>,V<u8>>)] type Alias;
        fn f(x: Result<Arc<u8>,Vec<u8>>);"#;
    let Err(error) = generate_items(nested) else {
        panic!("accepted duplicate Result")
    };
    assert!(
        error
            .to_string()
            .contains("same native type; use one spelling"),
        "{error}"
    );
    generate_items(&nested.replace("R<A<u8>,V<u8>>", "R<V<u8>,A<u8>>")).unwrap();
}

#[test]
fn value_carriers_share_template_expansion_limits() {
    let check = |ty: &str, expected: Option<&str>| {
        let result = generate_items(&format!("fn f(v: {ty});"));
        if let Some(message) = expected {
            let Err(error) = result else {
                panic!("accepted {message}")
            };
            assert!(error.to_string().contains(message), "{error}");
        } else {
            result.unwrap();
        }
    };
    let mut depth = "Result<Arc<u8>, Weak<u8>>".to_owned();
    for _ in 2..16 {
        depth = format!("Option<{depth}>");
    }
    check(&depth, None);
    check(
        &format!("Option<{depth}>"),
        Some("template instance is nested too deeply"),
    );

    // Eleven binary levels contain 4095 nodes including the leaves.
    let mut tree = "u8".to_owned();
    for _ in 0..11 {
        tree = format!("Result<{tree},{tree}>");
    }
    check(&format!("Option<{tree}>"), None);
    check(
        &format!("Result<{tree},()>"),
        Some("expanded template instance is too large"),
    );
}

#[test]
fn closed_arguments_reject_erased_lifetimes() {
    for (item, message) in [
        (
            "type X<'a>; fn f<'a>(v: Result<UniquePtr<X<'a>>, u8>);",
            "owned bridge values cannot erase",
        ),
        (
            "type X<'a>; fn f(v: Option<SharedPtr<X>>);",
            "owned bridge values cannot erase",
        ),
        (
            "type X<'a>; fn f<'a>(v: UniquePtr<CxxOptional<X<'a>>>);",
            "native template arguments cannot erase",
        ),
        (
            "type X<'a>; fn f(v: &CxxVector<CxxOptional<X>>);",
            "native template arguments cannot erase",
        ),
        (
            "type X = crate::Other<'static>; fn f(v: &CxxList<X>);",
            "without a borrowed lifetime",
        ),
        (
            "type X = crate::Other<'static>; #[cxx_template] type H<T>; #[cxx_instance(H<H<X>>)] type A;",
            "cannot erase a borrowed lifetime through an alias",
        ),
        (
            "type X; #[cxx_template] type H<T>; #[cxx_instance(H<X>)] type A<'a> = crate::A<'a>;",
            "named template instance cannot erase",
        ),
    ] {
        let Err(error) = generate_items(item) else {
            panic!("accepted {item}")
        };
        assert!(error.to_string().contains(message), "{item} -- {error}");
    }
    // The upstream handle API carries this lifetime in its Rust signature.
    generate_items("type X<'a>; fn f<'a>(s: &'a CxxString) -> UniquePtr<X<'a>>;").unwrap();
}

#[test]
fn shared_borrows_project_extension_pointers_without_ownership() {
    for pointer in ["SharedPtr", "WeakPtr", "UniquePtr"] {
        let item = format!("fn inspect(v: &{pointer}<CxxList<i32>>);");
        let output = generate_items(&item).unwrap();
        let code = str::from_utf8(&output.implementation).unwrap();
        assert_eq!(code.matches("$read(").count(), 1, "{item}");
        assert_eq!(code.matches("$measure(").count(), 1, "{item}");
        for op in [
            "$drop(",
            "$release(",
            "$clone(",
            "$upgrade(",
            "$new(",
            "$null(",
        ] {
            assert!(!code.contains(op), "{item} emitted {op}");
        }
    }
    let mixed = generate_items(
        "fn view(v: &SharedPtr<CxxList<i32>>); fn make() -> SharedPtr<CxxList<i32>>;",
    )
    .unwrap();
    let code = str::from_utf8(&mixed.implementation).unwrap();
    assert_eq!(code.matches("$drop(").count(), 1);
    assert_eq!(code.matches("$clone(").count(), 1);
    assert!(!code.contains("$read("));
}

#[test]
fn repeated_projections_share_operations_and_reserve_marker_names() {
    let output =
        generate_items("fn f(a: &CxxList<i32>, b: &CxxList<u8>, c: &CxxList<i32>);").unwrap();
    let code = str::from_utf8(&output.implementation).unwrap();
    assert_eq!(code.matches("$measure(").count(), 2);
    assert_eq!(code.matches("$project(").count(), 2);
    let Err(error) = generate_items("type cxxbridgeNativeOps; fn f(v: &CxxList<i32>);") else {
        panic!("accepted a reserved marker name");
    };
    assert!(
        error
            .to_string()
            .contains("identifiers starting with cxxbridge are reserved"),
        "{error}"
    );
}

#[test]
fn sequence_and_expected_readers_request_only_projections() {
    let output = generate_header_and_cc(
        quote::quote! {
            #[cxx::bridge] mod ffi {
                unsafe extern "C++" {
                    type Item;
                    fn read(a: &CxxExpected<CxxDeque<CxxList<Item>>, Item>,
                            b: &CxxList<Item>, c: &LinkedList<VecDeque<i32>>);
                }
            }
        },
        &Opt::default(),
    )
    .unwrap();
    let code = str::from_utf8(&output.implementation).unwrap();
    for header in ["expected", "deque", "list"] {
        assert!(code.contains(&format!("#include <{header}>")));
    }
    assert_eq!(code.matches("$measure(").count(), 3);
    assert!(code.contains("::std::addressof(v->error())"));
    for absent in ["$lookup(", "$drop(", "$clone(", "$new(", "v->value()"] {
        assert!(!code.contains(absent), "unexpected {absent}");
    }
}

#[test]
fn list_pair_array_reads_are_projection_only() {
    let output =
        generate_items("type Item; fn inspect(v: &CxxList<CxxPair<Item, CxxArray<u16, 3>>>);")
            .unwrap();
    let code = str::from_utf8(&output.implementation).unwrap();
    assert_eq!(code.matches("$measure(").count(), 3);
    assert_eq!(code.matches("$project(").count(), 3);
    for absent in [
        "$drop(",
        "$clone(",
        "$new(",
        "$reserve(",
        "$try_reserve(",
        "$push_back(",
        "$pop_back(",
        "$release(",
        "$raw(",
        "$null(",
        "$read(",
    ] {
        assert!(!code.contains(absent), "unexpected {absent}");
    }
}
