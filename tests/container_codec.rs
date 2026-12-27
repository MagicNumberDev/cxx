//! Run with `cargo test --test container_codec`.
mod cpp_compile;

use indoc::indoc;
use quote::quote;

const CODEC_HEADER: &str = include_str!("../include/cxx_codec.h");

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
    test.write_file("rust/cxx_codec.h", CODEC_HEADER);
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

#[test]
fn generated_bridge_and_composition_accept_one_way_function_pointers() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "probe")]
        mod ffi {
            unsafe extern "C++" {
                include!("probe.h");
                #[cxx_arg(name = "value", via = "probe::ReadText")]
                #[cxx_return(via = "probe::WriteText")]
                fn single(value: i32) -> Result<i32>;

                #[cxx_arg(name = "value", via = "probe::In")]
                #[cxx_return(via = "probe::Out")]
                fn convert(value: Option<Vec<i32>>) -> Result<Option<Vec<i32>>>;

                #[cxx_arg(name = "value", via = "probe::Owned")]
                #[cxx_return(via = "probe::Owned")]
                fn nested(value: UniquePtr<CxxOptional<i32>>) -> Result<UniquePtr<CxxOptional<i32>>>;
            }
        }
    });
    test.write_file("rust/cxx_codec.h", CODEC_HEADER);
    test.write_file(
        "probe.h",
        indoc! {r#"
        #include "rust/cxx_codec.h"
        namespace probe {
        template <typename T>
        struct Read {
          using Native = T;
          using Repr = std::int32_t;
          static Native decode(Repr) noexcept;
          static constexpr auto lift = &decode;
        };
        template <typename T>
        struct Write {
          using Native = T;
          using Repr = std::int32_t;
          static Repr encode(Native);
          static constexpr auto lower = &encode;
        };
        using ReadText = Read<std::string>;
        using WriteText = Write<std::string>;
        std::string single(std::string);

        template <typename C>
        using List = rust::codec::Optional<rust::codec::Vector<C>>;
        using In = List<ReadText>;
        using Out = List<WriteText>;
        using Texts = std::optional<std::vector<std::string>>;
        Texts convert(Texts);

        using Inner = std::optional<std::int32_t>;
        using Owned = rust::codec::OptionalOwned<Inner>;
        std::optional<Inner> nested(std::optional<Inner>);
        }
    "#},
    );
    test.compile_with_std("c++17").assert_success();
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
    "};
    for leaf in [
        "std::string_view",
        "rust::Str",
        "rust::Slice<const int>",
        "const int *",
        "Unknown",
    ] {
        reject(
            declarations,
            &format!("UniqueValue<std::vector<std::optional<{leaf}>>>"),
            "Native must own its data",
        );
    }
    for ty in [
        "Unknown",
        "std::string_view",
        "std::optional<std::vector<const int *>>",
    ] {
        reject(
            declarations,
            &format!("OptionalOwned<{ty}>"),
            "Native must own its data",
        );
    }
}

#[test]
fn owned_native_still_requires_safe_moves_and_destruction() {
    let declarations = indoc! {"
        struct Immovable { Immovable(Immovable &&) = delete; };
        struct ThrowsOnMove { ThrowsOnMove(ThrowsOnMove &&) noexcept(false); };
        struct ThrowsOnDrop {
          ThrowsOnDrop(ThrowsOnDrop &&) noexcept;
          ~ThrowsOnDrop() noexcept(false);
        };
        template <>
        struct rust::codec::IsOwnedNative<Immovable> : std::true_type {};
        template <>
        struct rust::codec::IsOwnedNative<ThrowsOnMove> : std::true_type {};
        template <>
        struct rust::codec::IsOwnedNative<ThrowsOnDrop> : std::true_type {};
    "};
    for codec in [
        "Vector<probe::Element<ThrowsOnMove, std::int32_t>>",
        "UniqueValue<std::vector<std::optional<ThrowsOnMove>>>",
        "OptionalOwned<Immovable>",
        "OptionalOwned<std::vector<ThrowsOnMove>>",
    ] {
        reject(
            declarations,
            codec,
            "Native requires nonthrowing move construction",
        );
    }
    for codec in [
        "UniqueValue<std::vector<std::optional<ThrowsOnDrop>>>",
        "OptionalOwned<std::vector<ThrowsOnDrop>>",
    ] {
        reject(
            declarations,
            codec,
            "Native requires nonthrowing destruction",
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
    for outer in ["Optional", "Vector"] {
        for inner in ["probe::Codec", "rust::codec::OptionalOwned<std::string>"] {
            reject("", &format!("{outer}<{inner}>"), "unsupported element Repr");
        }
    }
    let owned = indoc! {"
        struct Owned { std::int32_t value; };
        template <>
        struct rust::codec::IsOwnedNative<Owned> : std::true_type {};
    "};
    reject(
        owned,
        "Identity<Owned>",
        "Identity requires an owned bridge leaf",
    );
    for repr in ["Owned", "rust::Option<Owned>", "rust::Vec<Owned>"] {
        reject(
            owned,
            &format!("Optional<probe::Element<Owned, {repr}>>"),
            "unsupported element Repr",
        );
    }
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
fn element_signatures_are_checked_on_use() {
    let declarations = indoc! {"
        using Text = probe::Element<std::string, rust::String>;
        struct BorrowInput : Text { static Native lift(const Repr &); };
        struct BorrowOutput : Text { static const Repr &lower(Native); };
        struct Types { using Native = std::string; using Repr = rust::String; };
        struct ReadOnly : Types { static Native lift(Repr); };
        struct WriteOnly : Types { static Repr lower(Native); };
        struct BadRead : Types { static Native (*lift)(const Repr &); };
        struct BadWrite : Types { static const Repr &(*lower)(Native); };

        // The other direction remains usable even with a wrong signature.
        void valid() {
          rust::codec::Vector<BorrowInput>::lower({});
          rust::codec::Optional<BorrowOutput>::lift({});
          rust::codec::Optional<ReadOnly>::lift({});
          rust::codec::Vector<WriteOnly>::lower({});
        }
    "};
    probe(declarations)
        .compile_with_std("c++17")
        .assert_success();

    // Instantiate the actual conversion, including through a second adapter.
    for (call, diagnostic) in [
        (
            "Optional<BadRead>::lift",
            "element lift must be Native(Repr)",
        ),
        (
            "Vector<BadWrite>::lower",
            "element lower must be Repr(Native)",
        ),
        (
            "Vector<BorrowInput>::lift",
            "element lift must be Native(Repr)",
        ),
        (
            "Optional<BorrowOutput>::lower",
            "element lower must be Repr(Native)",
        ),
        (
            "Optional<rust::codec::Vector<WriteOnly>>::lift",
            "element lift must be Native(Repr)",
        ),
        (
            "Optional<rust::codec::Vector<ReadOnly>>::lower",
            "element lower must be Repr(Native)",
        ),
    ] {
        probe(&format!(
            "{declarations}\nvoid invalid() {{ rust::codec::{call}({{}}); }}"
        ))
        .compile_with_std("c++17")
        .expect_error_containing(diagnostic);
    }
}

// Link a standalone C++17 executable so move, destruction and allocation
// behavior is checked at runtime, without requiring a Rust layout for Item.
fn run_cpp(source: &str) {
    use std::fs;
    use std::process::Command;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("rust")).unwrap();
    fs::write(root.join("rust/cxx.h"), cxx_gen::HEADER).unwrap();
    fs::write(root.join("rust/cxx_codec.h"), CODEC_HEADER).unwrap();
    let prelude = indoc! {r#"
        #include "rust/cxx_codec.h"
        #include <cstdio>
        #define CHECK(condition) do { if (!(condition)) { \
          std::fprintf(stderr, "line %d: %s\n", __LINE__, #condition); return 1; \
        } } while (false)
    "#};
    fs::write(root.join("probe.cc"), format!("{prelude}\n{source}")).unwrap();
    let exe = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let compiler = cc::Build::new()
        .cpp(true)
        .include(root)
        .out_dir(root)
        .opt_level(0)
        .host(target_tuple::TARGET)
        .target(target_tuple::TARGET)
        .get_compiler();
    let mut build = compiler.to_command();
    build.current_dir(root).arg("probe.cc");
    if compiler.is_like_msvc() {
        build.args(["/std:c++17", "/EHsc", "/Fe:probe.exe"]);
    } else {
        build.args(["-std=c++17", "-o"]).arg(&exe);
    }
    for command in [&mut build, Command::new(&exe).current_dir(root)] {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{} failed ({})\n{}{}",
            command.get_program().display(),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }
}

#[test]
fn optional_owned_moves_only_present_values_and_propagates_allocation_failure() {
    run_cpp(indoc! {r"
        struct Item {
          inline static int moves = 0, drops = 0, allocations = 0, frees = 0;
          inline static bool fail = false;
          int value;
          explicit Item(int value) : value(value) {}
          Item(Item &&other) noexcept : value(other.value) { ++moves; }
          ~Item() noexcept { ++drops; }
          static void *operator new(std::size_t size) {
            if (fail) throw std::bad_alloc();
            ++allocations;
            return ::operator new(size);
          }
          static void operator delete(void *ptr) noexcept {
            ++frees;
            ::operator delete(ptr);
          }
        };
        static_assert(!std::is_copy_constructible_v<Item>);
        static_assert(!std::is_default_constructible_v<Item>);

        struct NullNew : Item {
          using Item::Item;
          static void *operator new(std::size_t) noexcept { return nullptr; }
        };
        template <> struct rust::codec::IsOwnedNative<Item> final : std::true_type {};
        template <> struct rust::codec::IsOwnedNative<NullNew> : std::true_type {};

        int main() {
          using namespace rust::codec;
          using Owned = OptionalOwned<Item>;
          static_assert(IsOwnedNative<std::vector<Item>>::value);
          static_assert(IsOwnedNative<std::optional<Item>>::value);
          static_assert(std::is_same_v<Owned::Native, std::optional<Item>>);
          static_assert(std::is_same_v<Owned::Repr, std::unique_ptr<Item>>);
          CHECK(!Owned::lift(nullptr));
          CHECK(!Owned::lower(std::nullopt));
          CHECK(Item::allocations == 0 && Item::moves == 0 && Item::drops == 0);

          {
            auto input = std::make_unique<Item>(42);
            auto output = Owned::lower(Owned::lift(std::move(input)));
            CHECK(!input && output && output->value == 42);
            CHECK(Item::allocations == 2 && Item::frees == 1);
            CHECK(Item::moves == 2 && Item::drops == 2);
          }
          CHECK(Item::frees == 2 && Item::drops == 3);

          // A failed allocation must destroy the still-engaged value and
          // propagate bad_alloc, never return a successful absence.
          Item::fail = true;
          try {
            Owned::lower(Owned::Native(std::in_place, 1));
            return 2;
          } catch (const std::bad_alloc &) {}
          CHECK(Item::moves == 2 && Item::drops == 4);
          try {
            OptionalOwned<NullNew>::lower(std::optional<NullNew>(std::in_place, 2));
            return 3;
          } catch (const std::bad_alloc &) {}
          CHECK(Item::moves == 2 && Item::drops == 5);
          CHECK(Item::allocations == Item::frees);
          return 0;
        }
    "});
}

#[test]
fn optional_owned_keeps_an_empty_inner_value_distinct_from_absence() {
    run_cpp(indoc! {r"
        int main() {
          using namespace rust::codec;
          using Inner = std::optional<std::int32_t>;
          using Owned = OptionalOwned<Inner>;
          using Whole = UniqueValue<Inner>;
          using Nested = Optional<Optional<Identity<std::int32_t>>>;
          static_assert(std::is_same_v<Owned::Native, Nested::Native>);
          static_assert(std::is_same_v<Owned::Repr, Whole::Repr>);

          // Both optional representations preserve None, Some(None) and Some(Some(7)).
          for (const auto &value : {Owned::Native(), Owned::Native(std::in_place),
                                    Owned::Native(std::in_place, 7)}) {
            auto handle = Owned::lower(value);
            CHECK(bool(handle) == value.has_value());
            if (handle) CHECK(*handle == *value);
            CHECK(Owned::lift(std::move(handle)) == value);
            CHECK(Nested::lift(Nested::lower(value)) == value);
          }

          auto empty = Whole::lower(std::nullopt);
          CHECK(empty && !*empty);
          CHECK(!Whole::lift(std::move(empty)));
          try {
            Whole::lift(nullptr);
            return 2;
          } catch (const std::invalid_argument &) {}

          using Rows = std::vector<Inner>;
          using Batch = OptionalOwned<Rows>;
          auto zero = Batch::lower(Rows{});
          CHECK(zero && zero->empty());
          auto input = std::make_unique<Rows>();
          input->push_back(std::nullopt);
          input->push_back(42);
          auto *data = input->data();
          auto output = Batch::lower(Batch::lift(std::move(input)));
          CHECK(output && output->data() == data && output->size() == 2);
          CHECK(!output->at(0) && output->at(1) == 42);
          return 0;
        }
    "});
}
