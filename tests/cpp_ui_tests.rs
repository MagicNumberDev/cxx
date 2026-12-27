mod cpp_compile;

use std::sync::OnceLock;

use indoc::indoc;
use quote::quote;

/// Whether the C++ compiler in use provides `__builtin_is_cpp_trivially_relocatable`.
/// With strict checking enabled, Clang also checks trivial relocatability.
fn compiler_has_cpp_trivially_relocatable() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| {
        let test = cpp_compile::Test::new(quote! {
            #[cxx::bridge]
            mod ffi {
                unsafe extern "C++" {
                    include!("probe.h");
                }
            }
        });
        test.write_file(
            "probe.h",
            indoc! {"
                #if defined(__clang__)
                #if __has_builtin(__builtin_is_cpp_trivially_relocatable)
                #error cxx_has_cpp_trivially_relocatable
                #endif
                #endif
            "},
        );
        test.compile()
            .errors()
            .iter()
            .any(|line| line.contains("cxx_has_cpp_trivially_relocatable"))
    })
}

/// Compiles a bridge that passes the C++ type `T` declared in `header` by
/// value to a C++ function `take`.
fn compile_by_value_alias(header: &str) -> cpp_compile::CompilationResult {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                type T = crate::T;
                fn take(arg: T);
            }
        }
    });
    test.write_file("include.h", header);
    test.compile()
}

// Upstream accepts these types. Only strict mode on a compiler with the
// builtin should reject them.
fn check_relocation_modes(header: &str) {
    compile_by_value_alias(header).assert_success();
    let strict = format!("#define CXXBRIDGE1_STRICT_RELOCATABILITY\n{header}");
    let result = compile_by_value_alias(&strict);
    if compiler_has_cpp_trivially_relocatable() {
        assert!(
            result
                .expect_single_error()
                .contains("trivially relocatable")
        );
    } else {
        result.assert_success();
    }
}

#[test]
fn test_by_value_type_with_custom_copy_assignment() {
    check_relocation_modes(indoc! {"
        struct T {
          T &operator=(const T &);
          int x;
        };
        void take(T arg);
    "});
}

#[test]
fn test_by_value_type_with_custom_move_assignment() {
    check_relocation_modes(indoc! {"
        struct T {
          T(T &&) = default;
          T &operator=(T &&);
          int x;
        };
        void take(T arg);
    "});
}

/// A defaulted virtual destructor is accepted by
/// `__builtin_is_cpp_trivially_relocatable`, but Rust would never run it, so
/// `rust::IsRelocatable` must keep requiring trivial destructibility.
#[test]
fn test_by_value_type_with_virtual_destructor() {
    let result = compile_by_value_alias(indoc! {"
        struct T {
          virtual ~T() = default;
          int x;
        };
        void take(T arg);
    "});
    assert!(
        result
            .expect_single_error()
            .contains("trivially destructible")
    );
}

/// The stricter criterion must keep accepting ordinary C structs.
#[test]
fn test_by_value_plain_struct() {
    let result = compile_by_value_alias(indoc! {"
        struct T {
          int x;
          double y;
        };
        void take(T arg);
    "});
    result.assert_success();
}

/// A type rejected by the default criterion can still opt in.
#[test]
fn test_by_value_type_opting_into_relocatability() {
    let result = compile_by_value_alias(indoc! {"
        #define CXXBRIDGE1_STRICT_RELOCATABILITY
        #include <type_traits>
        struct T {
          T &operator=(const T &);
          int x;
          using IsRelocatable = std::true_type;
        };
        void take(T arg);
    "});
    result.assert_success();
}

/// This is a regression test for `static_assert(::rust::is_complete...)`
/// which we started to emit in <https://github.com/dtolnay/cxx/commit/534627667>
#[test]
fn test_unique_ptr_of_incomplete_foward_declared_pointee() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                type ForwardDeclaredType;
            }
            impl UniquePtr<ForwardDeclaredType> {}
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            class ForwardDeclaredType;
        "},
    );
    let err_msg = test.compile().expect_single_error();
    assert!(err_msg.contains("definition of `::ForwardDeclaredType` is required"));
}

/// This is a regression test for returning a struct with reference members
/// across extern "C" without triggering Clang's `-Wreturn-type-c-linkage`. See
/// also: <https://github.com/dtolnay/cxx/issues/1753>
///
/// Note that the original repro required explicitly opting into extra C/C++
/// warnings (as already done by `.github/workflows/ci.yml`):
///
/// ```sh
/// $ CXX=clang++ CXXFLAGS="-Werror -Wall -Wpedantic" cargo test --test cpp_ui_tests
/// ```
///
/// This is a separate test from `tests/ffi/lib.rs` and `tests/ffi/module.rs` to
/// avoid the risk that some other input (e.g. callback functions) will suppress
/// the warning via `out.pragma.return_type_c_linkage = true` and `#pragma clang
/// diagnostic ignored "-Wreturn-type-c-linkage"`.
#[test]
fn test_return_struct_with_ref() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            struct StructWithRef<'a> {
                r: &'a usize,
            }

            unsafe extern "C++" {
                include!("include.h");
                fn c_return_struct_with_ref<'a>(r: &'a usize) -> StructWithRef<'a>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include <cstddef>
            struct StructWithRef;
            StructWithRef c_return_struct_with_ref(size_t const &r);
        "},
    );
    test.compile().assert_success();
}

/// The bridge only borrows a named instance of a template here, so neither the
/// template nor its argument needs a definition. The header declares nothing
/// under the instance's Rust name.
#[test]
fn test_template_instance_borrowed_without_definition() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                type Node;

                #[cxx_template]
                type Handle<T>;

                #[cxx_instance(Handle<Node>)]
                type NodeHandle;

                fn inspect(handle: &NodeHandle) -> usize;
                fn replace(handle: Pin<&mut NodeHandle>, by: usize);
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include <cstddef>
            namespace tests {
            class Node;
            template <typename T>
            class Handle;
            size_t inspect(const Handle<Node> &handle);
            void replace(Handle<Node> &handle, size_t by);
            } // namespace tests
        "},
    );
    test.compile().assert_success();
}

/// Destroying an instance through `UniquePtr` needs the definition of that
/// specialization. The generated code names it by its template expression,
/// which is what the C++ compiler reports.
#[test]
fn test_template_instance_unique_ptr_of_undefined_specialization() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                type Node;

                #[cxx_template]
                type Handle<T>;

                #[cxx_instance(Handle<Node>)]
                type NodeHandle;

                fn make_handle() -> UniquePtr<NodeHandle>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include \"rust/cxx.h\"
            #include <cstddef>
            #include <memory>
            namespace tests {
            class Node;
            template <typename T>
            class Handle;
            std::unique_ptr<Handle<Node>> make_handle();
            } // namespace tests
        "},
    );
    let err_msg = test.compile().expect_single_error();
    assert!(err_msg.contains("definition of `::tests::Handle< ::tests::Node>` is required"));
}

/// The bridge destroys an instance wherever it destroys a `UniquePtr` to it, so
/// an instance that cannot be destroyed there is rejected by the C++ compiler.
#[test]
fn test_template_instance_with_private_destructor() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                type Node;

                #[cxx_template]
                type Handle<T>;

                #[cxx_instance(Handle<Node>)]
                type NodeHandle;

                fn make_handle() -> UniquePtr<NodeHandle>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include \"rust/cxx.h\"
            #include <cstddef>
            #include <memory>
            namespace tests {
            class Node {
            public:
              explicit Node(size_t value) : n(value) {}
              size_t n;
            };
            template <typename T>
            class Handle {
            public:
              explicit Handle(T inner) : value(inner) {}
            private:
              ~Handle() {}
              T value;
            };
            std::unique_ptr<Handle<Node>> make_handle();
            } // namespace tests
        "},
    );
    let err_msg = test.compile().expect_single_error();
    // Every compiler names the destructor that cannot be reached.
    assert!(err_msg.contains("~Handle"), "{err_msg}");
}

/// Instances of instances and instances of templates with several arguments
/// are spelled as fully qualified template expressions.
#[test]
fn test_nested_template_instances() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "demo")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                type Node;

                #[cxx_template]
                type Handle<T>;

                #[cxx_template]
                type Pair<T, U>;

                #[cxx_instance(Handle<Node>)]
                type HandleOfNode;

                #[cxx_instance(Handle<HandleOfNode>)]
                type HandleOfHandleOfNode;

                #[cxx_instance(Pair<HandleOfNode, HandleOfHandleOfNode>)]
                type Entry;

                fn make_handle(value: usize) -> UniquePtr<HandleOfNode>;
                fn nested_value(entry: &Entry) -> usize;
                fn make_entry(value: usize) -> UniquePtr<Entry>;
                fn take_entry(entry: UniquePtr<Entry>) -> usize;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include \"rust/cxx.h\"
            #include <cstddef>
            #include <memory>
            #include <utility>
            namespace demo {
            class Node {
            public:
              explicit Node(size_t value) : n(value) {}
              size_t n;
            };
            template <typename T>
            class Handle {
            public:
              explicit Handle(T inner) : value(std::move(inner)) {}
              T value;
            };
            template <typename K, typename V>
            struct Pair {
              K key;
              V value;
            };
            std::unique_ptr<Handle<Node>> make_handle(size_t value);
            size_t nested_value(const Pair<Handle<Node>, Handle<Handle<Node>>> &entry);
            std::unique_ptr<Pair<Handle<Node>, Handle<Handle<Node>>>> make_entry(size_t value);
            size_t take_entry(std::unique_ptr<Pair<Handle<Node>, Handle<Handle<Node>>>> entry);
            } // namespace demo
        "},
    );
    test.compile().assert_success();
}

fn native_return_test(codec: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                type Node;

                #[cxx_template]
                type NativeBox<T>;

                #[cxx_instance(NativeBox<Node>)]
                type NodeBox;

                #[cxx_return(native = NodeBox, via = "tests::Codec")]
                fn make() -> Result<SharedPtr<Node>>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include \"rust/cxx.h\"
                #include <memory>
                #include <utility>
                namespace tests {{
                class Node {{}};
                template <typename T>
                class NativeBox {{
                public:
                  explicit NativeBox(T value) : value(std::move(value)) {{}}
                  T value;
                }};
                {codec}
                NativeBox<Node> make();
                }} // namespace tests
            "},
            codec = codec,
        ),
    );
    test
}

#[test]
fn test_native_return_codec_native_mismatch() {
    let test = native_return_test(indoc! {"
        struct Codec {
          using Native = int;
          using Repr = std::shared_ptr<Node>;
          static Repr lower(NativeBox<Node> value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::Native must be the native return type"),
        "{err_msg}",
    );
}

#[test]
fn test_native_return_codec_repr_mismatch() {
    let test = native_return_test(indoc! {"
        struct Codec {
          using Native = NativeBox<Node>;
          using Repr = int;
          static std::shared_ptr<Node> lower(NativeBox<Node> value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::Repr must be the bridge return type"),
        "{err_msg}",
    );
}

#[test]
fn test_native_return_codec_lower_mismatch() {
    let test = native_return_test(indoc! {"
        struct Codec {
          using Native = NativeBox<Node>;
          using Repr = std::shared_ptr<Node>;
          static Repr lower(const NativeBox<Node> &value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::lower must be Repr(Native)"),
        "{err_msg}",
    );
}

#[test]
fn test_native_return_requires_exceptions() {
    let test = native_return_test(indoc! {"
        struct Codec {
          using Native = NativeBox<Node>;
          using Repr = std::shared_ptr<Node>;
          static Repr lower(NativeBox<Node> value);
        };
    "});
    test.compile_without_exceptions()
        .expect_error_containing("#[cxx_return] requires C++ exceptions to be enabled");
}

fn native_arg_test(codec: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                type Node;

                #[cxx_template]
                type NativeBox<T>;

                #[cxx_instance(NativeBox<Node>)]
                type NodeBox;

                #[cxx_arg(name = "node", native = NodeBox, via = "tests::Codec")]
                fn take(node: SharedPtr<Node>) -> Result<()>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include \"rust/cxx.h\"
                #include <memory>
                #include <utility>
                namespace tests {{
                class Node {{}};
                template <typename T>
                class NativeBox {{
                public:
                  explicit NativeBox(T inner) : value(std::move(inner)) {{}}
                  T value;
                }};
                {codec}
                void take(NativeBox<Node> node);
                }} // namespace tests
            "},
            codec = codec,
        ),
    );
    test
}

#[test]
fn test_native_arg_codec_native_mismatch() {
    let test = native_arg_test(indoc! {"
        struct Codec {
          using Native = int;
          using Repr = std::shared_ptr<Node>;
          static NativeBox<Node> lift(std::shared_ptr<Node> value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::Native must be the native argument type"),
        "{err_msg}",
    );
}

#[test]
fn test_native_arg_codec_repr_mismatch() {
    let test = native_arg_test(indoc! {"
        struct Codec {
          using Native = NativeBox<Node>;
          using Repr = int;
          static Native lift(std::shared_ptr<Node> value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::Repr must be the bridge argument type"),
        "{err_msg}",
    );
}

#[test]
fn test_native_arg_codec_lift_mismatch() {
    let test = native_arg_test(indoc! {"
        struct Codec {
          using Native = NativeBox<Node>;
          using Repr = std::shared_ptr<Node>;
          static Native lift(const std::shared_ptr<Node> &value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::lift must be Native(Repr)"),
        "{err_msg}",
    );
}

#[test]
fn test_native_arg_requires_exceptions() {
    let test = native_arg_test(indoc! {"
        struct Codec {
          using Native = NativeBox<Node>;
          using Repr = std::shared_ptr<Node>;
          static Native lift(std::shared_ptr<Node> value);
        };
    "});
    test.compile_without_exceptions()
        .expect_error_containing("#[cxx_arg] requires C++ exceptions to be enabled");
}

fn callback_arg_test(codec: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            extern "Rust" {
                type Transform;
                fn call(transform: &Transform, n: i32) -> i32;
            }

            unsafe extern "C++" {
                include!("include.h");

                #[cxx_arg(name = "transform", via = "tests::Codec")]
                fn install(transform: Box<Transform>) -> Result<()>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include \"rust/cxx.h\"
                #include <functional>
                namespace tests {{
                struct Transform;
                {codec}
                void install(std::function<std::int32_t(std::int32_t)> transform);
                }} // namespace tests
            "},
            codec = codec,
        ),
    );
    test
}

#[test]
fn test_callback_arg_codec_repr_mismatch() {
    let test = callback_arg_test(indoc! {"
        struct Codec {
          using Native = std::function<std::int32_t(std::int32_t)>;
          using Repr = int;
          static Native lift(rust::Box<Transform> value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::Repr must be the bridge argument type"),
        "{err_msg}",
    );
}

#[test]
fn test_callback_arg_codec_lift_mismatch() {
    let test = callback_arg_test(indoc! {"
        struct Codec {
          using Native = std::function<std::int32_t(std::int32_t)>;
          using Repr = rust::Box<Transform>;
          static Native lift(const Repr &value);
        };
    "});
    let err_msg = test.compile().expect_single_error();
    assert!(
        err_msg.contains("Codec::lift must be Native(Repr)"),
        "{err_msg}",
    );
}

#[test]
fn test_callback_arg_requires_exceptions() {
    let test = callback_arg_test(indoc! {"
        struct Codec {
          using Native = std::function<std::int32_t(std::int32_t)>;
          using Repr = rust::Box<Transform>;
          static Native lift(Repr value);
        };
    "});
    test.compile_without_exceptions()
        .expect_error_containing("#[cxx_arg] requires C++ exceptions to be enabled");
}

fn optional_arg_test(codec: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            struct OptInt {
                present: bool,
                value: i32,
            }

            unsafe extern "C++" {
                include!("include.h");

                #[cxx_return(via = "tests::Codec")]
                #[cxx_arg(name = "value", via = "tests::ArgCodec")]
                fn roundtrip(value: OptInt) -> Result<OptInt>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include \"rust/cxx.h\"
                #include <cstdint>
                #include <optional>
                namespace tests {{
                struct OptInt;
                struct ArgCodec {{
                  using Native = std::optional<std::int32_t>;
                  using Repr = OptInt;
                  static Native lift(Repr value);
                  static Repr lower(Native value);
                }};
                {codec}
                std::optional<std::int32_t> roundtrip(std::optional<std::int32_t> value);
                }} // namespace tests
            "},
            codec = codec,
        ),
    );
    test
}

#[test]
fn test_optional_int_codec() {
    let test = optional_arg_test(indoc! {"
        struct Codec {
          using Native = std::optional<std::int32_t>;
          using Repr = OptInt;
          static Native lift(Repr value);
          static Repr lower(Native value);
        };
    "});
    test.compile_with_std("c++20").assert_success();
}

#[test]
fn test_optional_return_repr_mismatch() {
    let test = optional_arg_test(indoc! {"
        struct Codec {
          using Native = std::optional<std::int32_t>;
          using Repr = int;
          static Native lift(OptInt value);
          static OptInt lower(Native value);
        };
    "});
    let err_msg = test.compile_with_std("c++20").expect_single_error();
    assert!(
        err_msg.contains("Codec::Repr must be the bridge return type"),
        "{err_msg}",
    );
}

#[test]
fn test_optional_return_lower_mismatch() {
    let test = optional_arg_test(indoc! {"
        struct Codec {
          using Native = std::optional<std::int32_t>;
          using Repr = OptInt;
          static Native lift(Repr value);
          static Repr lower(const Native &value);
        };
    "});
    let err_msg = test.compile_with_std("c++20").expect_single_error();
    assert!(
        err_msg.contains("Codec::lower must be Repr(Native)"),
        "{err_msg}",
    );
}

#[test]
fn test_upstream_bridge_without_extensions() {
    let test = cpp_compile::Test::new(include_str!("abi/bridge.rs").parse().unwrap());
    test.write_file(
        "rust/cxx.h",
        "#error unexpected runtime header dependency\n",
    );
    test.write_file(
        "types.h",
        indoc! {r#"
            #pragma once
            #include <cstddef>
            #include <memory>
            #include <vector>
            namespace abi {
            struct Node {};
            std::unique_ptr<std::vector<Node>> nodes();
            const Node &first(const std::vector<Node> &);
            std::shared_ptr<Node> shared(const Node &);
            std::unique_ptr<Node> own();
            }
            #include "cxx_bridge.generated.h"
            static_assert(sizeof(abi::Point) == 2 * sizeof(std::int32_t), "");
            static_assert(alignof(abi::Point) == alignof(std::int32_t), "");
            static_assert(offsetof(abi::Point, x) == 0, "");
            static_assert(offsetof(abi::Point, y) == sizeof(std::int32_t), "");
        "#},
    );
    test.compile_with_std("c++14").assert_success();
    test.compile_without_exceptions().assert_success();
}

/// Extension-generated C++ refuses to compile against a runtime header that
/// does not define the extension protocol version, such as upstream cxx.h.
#[test]
fn test_extension_requires_matching_header() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            struct OptInt {
                present: bool,
                value: i32,
            }

            unsafe extern "C++" {
                include!("include.h");

                #[cxx_return(via = "tests::Codec")]
                #[cxx_arg(name = "value", via = "tests::Codec")]
                fn roundtrip(value: OptInt) -> Result<OptInt>;
            }
        }
    });
    test.write_file("rust/cxx.h", "#pragma once\n");
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include \"rust/cxx.h\"
            #include <cstdint>
            #include <optional>
            namespace tests {
            struct OptInt;
            struct Codec {
              using Native = std::optional<std::int32_t>;
              using Repr = OptInt;
              static Native lift(Repr value);
              static Repr lower(Native value);
            };
            std::optional<std::int32_t> roundtrip(std::optional<std::int32_t> value);
            } // namespace tests
        "},
    );
    test.compile()
        .expect_error_containing("requires the matching rust/cxx.h");
    test.write_file(
        "rust/cxx.h",
        "#pragma once\n#define CXXBRIDGE1_EXTENSIONS_VERSION 1\n",
    );
    test.compile()
        .expect_error_containing("cxx extensions protocol version mismatch");
}

fn native_arg_ref_test(native: &str, parameter: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                #[cxx_arg(name = "value", via = "tests::Codec")]
                fn take(value: u32) -> Result<()>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include \"rust/cxx.h\"
                #include <cstdint>
                namespace tests {{
                struct Codec {{
                  using Native = {native};
                  using Repr = ::std::uint32_t;
                  static Native lift(Repr value);
                }};
                void take({parameter});
                }} // namespace tests
            "},
            native = native,
            parameter = parameter,
        ),
    );
    test
}

fn native_return_ref_test(native: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                #[cxx_return(via = "tests::Codec")]
                fn get() -> Result<u32>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include \"rust/cxx.h\"
                #include <cstdint>
                namespace tests {{
                struct Codec {{
                  using Native = {native};
                  using Repr = ::std::uint32_t;
                  static Repr lower(Native value);
                }};
                {native} get();
                }} // namespace tests
            "},
            native = native,
        ),
    );
    test
}

#[test]
fn test_native_arg_value_native() {
    native_arg_ref_test("int", "int value")
        .compile()
        .assert_success();
}

#[test]
fn test_native_arg_const_ref_native() {
    native_arg_ref_test("const int &", "const int &value")
        .compile()
        .assert_success();
}

#[test]
fn test_native_arg_lvalue_ref_native() {
    native_arg_ref_test("int &", "int &value")
        .compile()
        .assert_success();
}

#[test]
fn test_native_arg_rvalue_ref_native() {
    native_arg_ref_test("int &&", "int &&value")
        .compile()
        .expect_error_containing("Codec::Native may not be an rvalue reference");
}

#[test]
fn test_native_return_value_native() {
    native_return_ref_test("int").compile().assert_success();
}

#[test]
fn test_native_return_const_ref_native() {
    native_return_ref_test("const int &")
        .compile()
        .assert_success();
}

#[test]
fn test_native_return_lvalue_ref_native() {
    native_return_ref_test("int &").compile().assert_success();
}

#[test]
fn test_native_return_rvalue_ref_native() {
    native_return_ref_test("int &&")
        .compile()
        .expect_error_containing("Codec::Native may not be an rvalue reference");
}

fn cxx_optional_test(bridge: proc_macro2::TokenStream, header: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(bridge);
    test.write_file("include.h", header);
    test
}

#[test]
fn test_cxx_optional_opaque_element_ops() {
    let test = cxx_optional_test(
        quote! {
            #[cxx::bridge(namespace = "tests")]
            mod ffi {
                unsafe extern "C++" {
                    include!("include.h");
                    type Node;
                    fn inspect(opt: &CxxOptional<Node>) -> bool;
                }
            }
        },
        indoc! {"
            #pragma once
            #include \"rust/cxx.h\"
            #include <optional>
            namespace tests {
            class Node {
            public:
              Node() = delete;
              Node(const Node &) = delete;
              Node(Node &&) = delete;
              Node &operator=(const Node &) = delete;
              Node &operator=(Node &&) = delete;
              explicit Node(int value);
              ~Node();
            };
            bool inspect(const std::optional<Node> &opt);
            } // namespace tests
        "},
    );
    test.compile_with_std("c++17").assert_success();
}

#[test]
fn span_uses_const_and_mutable_elements() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            extern "Rust" {
                fn shared(v: CxxSpan<&[i32]>) -> CxxSpan<&[i32]>;
                fn exclusive(v: CxxSpan<&mut [i32]>) -> Result<CxxSpan<&mut [i32]>>;
            }
        }
    });
    test.compile_with_std("c++20").assert_success();
    test.compile_with_std("c++17")
        .expect_error_containing("CxxSpan requires C++20");
}

#[test]
fn rust_option_is_independent_of_cpp17_optional() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            extern "Rust" {
                fn rust_option(v: Option<Option<u32>>) -> Option<Option<u32>>;
                fn moved(v: Option<String>) -> Result<Option<String>>;
            }
        }
    });
    test.compile_with_std("c++14").assert_success();
}

#[test]
fn native_views_include_string_view_and_keep_the_native_signature() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            extern "Rust" {
                fn echo(v: CxxStringView<'_>) -> CxxStringView<'_>;
                fn checked(v: CxxU16StringView<'_>) -> Result<CxxU16StringView<'_>>;
                fn wide(v: CxxWStringView<'_>);
                fn units(v: CxxU32StringView<'_>);
            }
        }
    });
    test.compile_with_std("c++17").assert_success();
    test.compile_with_std("c++14")
        .expect_error_containing("native string views require C++17");
}

#[test]
fn native_code_units_keep_their_overloads() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            unsafe extern "C++" {
                include!("select.h");
                #[cxx_name = "select_unit"]
                fn unit(c: CxxChar16) -> CxxChar16;
                #[cxx_name = "select_unit"]
                fn integer(c: u16) -> u16;
                #[cxx_template]
                type Tag<T>;
                #[cxx_instance(Tag<CxxChar32>)]
                type Text;
                fn tag(t: &Text);
            }
        }
    });
    test.write_file(
        "select.h",
        indoc! {"
        #include <cstdint>
        char16_t select_unit(char16_t);
        std::uint16_t select_unit(std::uint16_t);
        template <class T> struct Tag {};
        void tag(const Tag<char32_t> &);
    "},
    );
    test.compile_with_std("c++14").assert_success();
}

#[test]
fn native_char8_is_opt_in() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            extern "Rust" {
                fn next(c: CxxChar8) -> CxxChar8;
            }
        }
    });
    test.compile_with_std("c++20").assert_success();
    test.compile_with_std("c++17")
        .expect_error_containing("CxxChar8 requires C++20");
}

#[test]
fn optional_reference_requires_library_support() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            extern "Rust" {
                fn identity(v: Option<CxxRef<i32>>) -> Option<CxxRef<i32>>;
            }
        }
    });
    test.compile_with_std("c++17")
        .expect_error_containing("optional references require __cpp_lib_optional >= 202506L");
}

#[test]
fn native_reference_does_not_instantiate_ownership() {
    cxx_optional_test(quote! {
        #[cxx::bridge]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                type Node;
                fn inspect(a: CxxRef<UniquePtr<Node>>, b: CxxRef<SharedPtr<Node>>, c: CxxRef<CxxVector<Node>>);
            }
        }
    }, indoc! {"
        #include <memory>
        #include <vector>
        struct Node { ~Node() = delete; };
        void inspect(const std::unique_ptr<Node> &, const std::shared_ptr<Node> &, const std::vector<Node> &);
    "}).compile_with_std("c++17").assert_success();
}

#[test]
fn test_cxx_optional_scalar_requires_cxx17() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            extern "Rust" {
                fn check(opt: &CxxOptional<i32>) -> bool;
            }
        }
    });
    test.compile_with_std("c++17").assert_success();
    test.compile_with_std("c++14")
        .expect_error_containing("CxxOptional<T> requires C++17 or later");
}

#[test]
fn test_read_vector_without_destruction() {
    let test = cxx_optional_test(
        quote! {
            #[cxx::bridge]
            mod ffi {
                unsafe extern "C++" {
                    include!("include.h");
                    type Node;
                    fn observe(v: &CxxOptional<CxxVector<Node>>);
                }
            }
        },
        indoc! {"
            #include <optional>
            #include <vector>
            class Node {
              Node() = delete;
              Node(const Node &) = delete;
              Node(Node &&) = delete;
              ~Node() = delete;
            };
            void observe(const std::optional<std::vector<Node>> &);
        "},
    );
    test.compile_with_std("c++17").assert_success();
}

#[test]
fn pointer_projection_does_not_instantiate_a_deleter() {
    let test = cxx_optional_test(
        quote! {
            #[cxx::bridge]
            mod ffi {
                unsafe extern "C++" {
                    include!("include.h");
                    type Node;
                    fn inspect(
                        owners: &CxxVector<UniquePtr<Node>>,
                        shared: &CxxOptional<SharedPtr<Node>>,
                        weak: &CxxVector<WeakPtr<Node>>,
                    );
                }
            }
        },
        indoc! {"
            #include <memory>
            #include <optional>
            #include <vector>
            struct Node { ~Node() = delete; };
            void inspect(const std::vector<std::unique_ptr<Node>> &,
                         const std::optional<std::shared_ptr<Node>> &,
                         const std::vector<std::weak_ptr<Node>> &);
        "},
    );
    test.compile_with_std("c++17").assert_success();
}

#[test]
fn reserve_requires_nonthrowing_relocation_and_exceptions() {
    let reserve = |node: &str| {
        cxx_optional_test(
            quote! {
                #[cxx::bridge]
                mod ffi {
                    unsafe extern "C++" {
                        include!("include.h");
                        type Node;
                    }
                    #[cxx_reserve]
                    impl CxxVector<CxxOptional<Node>> {}
                }
            },
            node,
        )
    };
    let safe = reserve("struct Node { Node(Node &&) noexcept; };");
    safe.compile_with_std("c++17").assert_success();
    safe.compile_without_exceptions()
        .expect_error_containing("#[cxx_reserve] requires C++ exceptions");
    for node in [
        "struct Node { Node(const Node &) = delete; Node(Node &&) = delete; };",
        "struct Node { Node(const Node &) = delete; Node(Node &&) noexcept(false); };",
    ] {
        reserve(node)
            .compile_with_std("c++17")
            .expect_error_containing("#[cxx_reserve] requires nonthrowing element relocation");
    }
}

#[test]
fn map_read_does_not_require_comparison_or_exceptions() {
    cxx_optional_test(
        quote! {
            #[cxx::bridge] mod ffi {
                unsafe extern "C++" {
                    include!("include.h");
                    type Key;
                    fn inspect(v: &CxxMap<Key, i32>);
                }
            }
        },
        indoc! {"
        #include <map>
        #include <cstdint>
        struct Key { Key(const Key &) = delete; };
        void inspect(const std::map<Key, std::int32_t> &);
    "},
    )
    .compile_without_exceptions()
    .assert_success();
    let test = cxx_optional_test(
        quote! {
            #[cxx::bridge] mod ffi {
                impl CxxUnorderedMap<i32, i32> {}
            }
        },
        "",
    );
    test.compile_without_exceptions()
        .expect_error_containing("native lookup requires C++ exceptions");
    test.compile_with_std("c++17").assert_success();
}

#[test]
fn variants_require_cxx17_only_when_used() {
    let test = cxx_optional_test(
        quote! {
            #[cxx::bridge] mod ffi {
                impl CxxVariant<i32, i32, CxxPair<i32, CxxArray<u8, 2>>> {}
            }
        },
        "",
    );
    test.compile_with_std("c++14")
        .expect_error_containing("CxxVariant requires C++17 or later");
    test.compile_with_std("c++17").assert_success();
}
