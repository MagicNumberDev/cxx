//! Run with `cargo test --test container_codec`.
mod cpp_compile;

use indoc::indoc;
use quote::quote;

fn probe(extra: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "probe")]
        mod ffi {
            unsafe extern "C++" {
                include!("probe.h");
                #[cxx_arg(name = "rows", via = "probe::Codec")]
                #[cxx_return(via = "probe::Codec")]
                fn roundtrip(
                    rows: UniquePtr<CxxVector<CxxOptional<i32>>>,
                ) -> Result<UniquePtr<CxxVector<CxxOptional<i32>>>>;
            }
        }
    });
    // The C++ test harness stages rust/cxx.h in an isolated include tree.
    test.write_file(
        "rust/cxx_codec.h",
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/include/cxx_codec.h")),
    );
    let header = indoc! {r#"
        #include "rust/cxx_codec.h"
        #include <cstdint>
        #include <string_view>
        namespace probe {
        using Rows = std::vector<std::optional<std::int32_t>>;
        using Codec = rust::codec::UniqueValue<Rows>;
        Rows roundtrip(Rows);

        template <typename N, typename R>
        struct Element {
          using Native = N;
          using Repr = R;
          static Native lift(Repr);
          static Repr lower(Native);
        };
        }
    "#};
    test.write_file("probe.h", &format!("{header}\n{extra}"));
    test
}

#[test]
fn unique_value_uses_an_owning_bridge_and_requires_exceptions() {
    let test = probe("");
    test.compile_with_std("c++17").assert_success();
    test.compile_without_exceptions().expect_error_containing(
        "#[cxx_return] and #[cxx_arg] require C++ exceptions to be enabled",
    );
}

#[test]
fn optional_vector_composes_element_conversions() {
    probe(indoc! {"
        template <typename E>
        using List = rust::codec::Optional<rust::codec::Vector<E>>;
        using Texts = List<probe::Element<std::string, rust::String>>;
        static_assert(std::is_same_v<Texts::Native, std::optional<std::vector<std::string>>>);
        static_assert(std::is_same_v<Texts::Repr, rust::Option<rust::Vec<rust::String>>>);
        Texts::Repr convert(Texts::Repr input) {
          return Texts::lower(Texts::lift(std::move(input)));
        }
    "})
    .compile_with_std("c++17")
    .assert_success();
}

fn reject(declarations: &str, codec: &str, diagnostic: &str) {
    // Form a complete class to instantiate the codec's capability checks.
    let source = format!("{declarations}\nstatic_assert(sizeof(rust::codec::{codec}) > 0);");
    probe(&source)
        .compile_with_std("c++17")
        .expect_error_containing(diagnostic);
}

#[test]
fn native_transfer_checks_the_entire_tree() {
    let declarations = indoc! {"
        struct Unknown { const int *data; };
        struct ThrowsOnMove { ThrowsOnMove(ThrowsOnMove &&) noexcept(false); };
        struct ThrowsOnDrop {
          ThrowsOnDrop(ThrowsOnDrop &&) noexcept;
          ~ThrowsOnDrop() noexcept(false);
        };
        template <>
        struct rust::codec::IsOwnedNative<ThrowsOnMove> : std::true_type {};
        template <>
        struct rust::codec::IsOwnedNative<ThrowsOnDrop> : std::true_type {};
    "};
    reject(
        declarations,
        "Vector<probe::Element<ThrowsOnMove, std::int32_t>>",
        "Native must own its data",
    );
    for leaf in [
        "std::string_view",
        "rust::Str",
        "rust::Slice<const int>",
        "const int *",
        "Unknown",
        "ThrowsOnMove",
        "ThrowsOnDrop",
    ] {
        reject(
            declarations,
            &format!("UniqueValue<std::vector<std::optional<{leaf}>>>"),
            "Native must own its data",
        );
    }
}

#[test]
fn native_ownership_does_not_grant_a_rust_vec_layout() {
    for element in ["Optional", "Vector"] {
        reject(
            "",
            &format!("Vector<rust::codec::{element}<rust::codec::Identity<std::int32_t>>>"),
            "Vector requires a Rust Vec element safe to move and drop",
        );
    }
    reject("", "Vector<probe::Codec>", "unsupported element Repr");
    for repr in [
        "rust::Box<std::int32_t>",
        "rust::Str",
        "rust::Slice<const int>",
    ] {
        reject(
            "",
            &format!("Vector<probe::Element<std::int32_t, {repr}>>"),
            "unsupported element Repr",
        );
    }
}

#[test]
fn element_codecs_reject_borrowed_values() {
    for view in ["rust::Str", "std::string_view"] {
        reject(
            "",
            &format!("Identity<{view}>"),
            "Identity requires an owned bridge leaf",
        );
    }
    for native in [
        "std::string_view",
        "std::vector<std::string_view>",
        "int *",
        "int &",
    ] {
        reject(
            "",
            &format!("Optional<probe::Element<{native}, rust::String>>"),
            "Native must own its data",
        );
    }
}

#[test]
fn element_conversions_must_pass_values_in_both_directions() {
    let declarations = indoc! {"
        using Text = probe::Element<std::string, rust::String>;
        struct BorrowInput : Text { static Native lift(const Repr &); };
        struct BorrowOutput : Text { static const Repr &lower(Native); };
    "};
    reject(
        declarations,
        "Vector<BorrowInput>",
        "element lift must be Native(Repr)",
    );
    reject(
        declarations,
        "Optional<BorrowOutput>",
        "element lower must be Repr(Native)",
    );
}
