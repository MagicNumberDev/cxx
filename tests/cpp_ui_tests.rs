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

// Only the trailing scoped flag opts in. A legacy codec named CxxScoped
// still uses lift, even alongside a scoped argument in the same call.
fn scoped_codec_test(members: &str) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");

                #[cxx_arg(name = "a", via = "tests::Codec::CxxScoped", scoped)]
                #[cxx_arg(name = "b", via = "tests::CxxScoped")]
                fn result(a: u32, b: u32) -> Result<u32>;

                #[cxx_arg(name = "b", via = "tests::CxxScoped")]
                fn legacy(b: u32) -> Result<u32>;

                #[cxx_arg(name = "a", via = "tests::Codec", scoped)]
                fn scoped_void(a: u32) -> Result<()>;
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {r#"
            #pragma once
            #include "rust/cxx.h"
            #include <cstdint>
            namespace tests {{
            struct CxxScoped {{
              using Repr = std::uint32_t;
              using Native = int;
              using Storage = int;
              static Native lift(Repr);
              static Native view(Storage &) = delete;
            }};
            struct Codec {{
              using CxxScoped = Codec;
              using Repr = std::uint32_t;
              {members}
            }};
            std::uint32_t result(Codec::Native, int);
            std::uint32_t legacy(int);
            void scoped_void(Codec::Native);
            }} // namespace tests
        "#},
            members = members
        ),
    );
    test
}

#[test]
fn scoped_codec_uses_cxx11_lvalues_and_requires_exceptions() {
    let test = scoped_codec_test(indoc! {"
        using Storage = int;
        using Native = const int &;
        static Storage prepare(Repr);
        static Native view(Storage &) noexcept;
        static Native lift(Repr) = delete;
    "});
    test.compile_with_std("c++11").assert_success();
    test.compile_without_exceptions()
        .expect_error_containing("#[cxx_arg] requires C++ exceptions to be enabled");
}

#[test]
fn scoped_codec_returns_const_enum_alias() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            enum Value {
                Zero,
                One,
            }
            unsafe extern "C++" {
                include!("include.h");
                #[cxx_name = "Alias"]
                type Value;
                #[cxx_arg(name = x, via = tests::Adapter, scoped)]
                fn classify(x: u32) -> Result<Value>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include <cstdint>
            namespace tests {
            enum class Value : std::uint8_t { Zero = 0, One = 1 };
            using Alias = const Value;
            struct Adapter {
              using Repr = std::uint32_t;
              using Storage = Repr;
              using Native = const Storage &;
              static Storage prepare(Repr);
              static Native view(Storage &);
            };
            Alias classify(Adapter::Native);
            } // namespace tests
        "},
    );
    test.compile_with_std(if cfg!(target_env = "msvc") {
        "c++14"
    } else {
        "c++11"
    })
    .assert_success();
}

#[test]
fn scoped_codec_checks_prepare_and_view_signatures() {
    scoped_codec_test(indoc! {"
        using Storage = int;
        using Native = int;
        static Storage prepare(const Repr &);
        static Native view(Storage &);
    "})
    .compile()
    .expect_error_containing("Scoped codec prepare must be Storage(Repr)");
    scoped_codec_test(indoc! {"
        using Storage = int;
        using Native = int;
        static Storage prepare(Repr);
        static Native view(Storage);
    "})
    .compile()
    .expect_error_containing("Scoped codec view must be Native(Storage &)");
}

#[test]
fn scoped_codec_requires_owned_storage_and_nonthrowing_cleanup() {
    for storage in [
        "using Storage = int &;",
        "struct Storage { ~Storage() noexcept(false); };",
    ] {
        scoped_codec_test(&format!(
            indoc! {"
            {storage}
            using Native = int;
            static Storage prepare(Repr);
            static Native view(Storage &);
        "},
            storage = storage
        ))
        .compile()
        .expect_error_containing(
            "Scoped codec Storage must be an object with nonthrowing destruction",
        );
    }
    scoped_codec_test(indoc! {"
        using Storage = int;
        struct Native { ~Native() noexcept(false); };
        static Storage prepare(Repr);
        static Native view(Storage &);
    "})
    .compile()
    .expect_error_containing("Scoped codec requires nonthrowing Native destruction");
}

// A relocatable type can still throw on move. Neither taking over the
// unadapted tail nor committing the result is allowed to do so.
#[test]
fn scoped_codec_rejects_throwing_abi_transfers() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                type T = crate::T;
                #[cxx_arg(name = a, via = tests::Adapter, scoped)]
                fn transfer(a: u32, tail: T) -> Result<T>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #include <cstdint>
            #include <type_traits>
            namespace tests {
            struct T {
              using IsRelocatable = std::true_type;
              T(T &&) noexcept(false);
              int x;
            };
            struct Adapter {
              using Repr = std::uint32_t;
              using Storage = int;
              using Native = const int &;
              static Storage prepare(Repr);
              static Native view(Storage &);
            };
            T transfer(Adapter::Native, T);
            } // namespace tests
        "},
    );
    let result = test.compile();
    result.expect_error_containing("Scoped codec requires nonthrowing argument takeover");
    result.expect_error_containing("Scoped codec requires nonthrowing return transfer");
}

// Local and ItemHandle exist only on the Rust side. A codec argument must
// resolve to model::Item or tests::Handle<model::Item>, respectively.
fn template_codec_test(
    declarations: &proc_macro2::TokenStream,
    members: &str,
) -> cpp_compile::Test {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                #[namespace = "model"]
                #[cxx_name = "Item"]
                type Local;
                #[cxx_template]
                type Handle<T>;
                #[cxx_instance(Handle<Local>)]
                type ItemHandle;
                #declarations
            }
        }
    });
    test.write_file(
        "include.h",
        &format!(
            indoc! {"
                #pragma once
                #include <cstdint>
                #include <memory>
                namespace model {{ struct Item {{}}; }}
                namespace tests {{
                template <typename T> struct Handle {{ std::shared_ptr<T> item; }};
                template <typename T> struct Adapter {{
                  {members}
                }};
                void take(Handle<model::Item>);
                Handle<model::Item> make();
                }} // namespace tests
            "},
            members = members,
        ),
    );
    test
}

#[test]
fn template_codec_checks_native_repr_and_direction() {
    let arg = quote! {
        #[cxx_arg(name = x, native = ItemHandle, via = tests::Adapter<Local>)]
        fn take(x: SharedPtr<Local>) -> Result<()>;
    };
    let ret = quote! {
        #[cxx_return(native = ItemHandle, via = tests::Adapter<Local>)]
        fn make() -> Result<SharedPtr<Local>>;
    };
    // Keep the function signature correct when corrupting an alias so the
    // diagnostic identifies that alias. Supply exactly one direction.
    for (declaration, member, direction) in [
        (
            &arg,
            "static Handle<T> lift(std::shared_ptr<T>);",
            "argument",
        ),
        (
            &ret,
            "static std::shared_ptr<T> lower(Handle<T>);",
            "return",
        ),
    ] {
        let compile = |native: &str, repr: &str| {
            template_codec_test(
                declaration,
                &format!("using Native = {native}; using Repr = {repr}; {member}"),
            )
            .compile()
        };
        compile("Handle<T>", "std::shared_ptr<T>").assert_success();
        compile("T", "std::shared_ptr<T>").expect_error_containing(&format!(
            "Codec::Native must be the native {direction} type"
        ));
        compile("Handle<T>", "T")
            .expect_error_containing(&format!("Codec::Repr must be the bridge {direction} type"));
    }
    // Check both an absent method and a callable but inexact signature.
    for (declaration, member, diagnostic) in [
        (&arg, "static Repr lower(Native);", "lift"),
        (&ret, "static Native lift(Repr);", "lower"),
        (
            &arg,
            "static Native lift(const Repr &);",
            "Codec::lift must be Native(Repr)",
        ),
        (
            &ret,
            "static Repr lower(const Native &);",
            "Codec::lower must be Repr(Native)",
        ),
    ] {
        template_codec_test(
            declaration,
            &format!("using Native = Handle<T>; using Repr = std::shared_ptr<T>; {member}"),
        )
        .compile()
        .expect_error_containing(diagnostic);
    }
}

#[test]
fn template_codec_checks_scoped_storage_prepare_and_view() {
    let scoped = quote! {
        #[cxx_arg(name = x, native = ItemHandle, via = tests::Adapter<Local>, scoped)]
        fn take(x: SharedPtr<Local>) -> Result<()>;
    };
    let valid = indoc! {"
        using Native = Handle<T>;
        using Repr = std::shared_ptr<T>;
        using Storage = T;
        static Storage prepare(Repr);
        static Native view(Storage &);
    "};
    template_codec_test(&scoped, valid)
        .compile()
        .assert_success();
    for (from, to, diagnostic) in [
        (
            "using Storage = T;",
            "using Storage = T &;",
            "Scoped codec Storage must be an object with nonthrowing destruction",
        ),
        (
            "using Storage = T;",
            "struct Storage { ~Storage() noexcept(false); };",
            "Scoped codec Storage must be an object with nonthrowing destruction",
        ),
        (
            "prepare(Repr)",
            "prepare(const Repr &)",
            "Scoped codec prepare must be Storage(Repr)",
        ),
        (
            "view(Storage &)",
            "view(const Storage &)",
            "Scoped codec view must be Native(Storage &)",
        ),
    ] {
        template_codec_test(&scoped, &valid.replace(from, to))
            .compile()
            .expect_error_containing(diagnostic);
    }
}

// The nested native type stays entirely in C++. The other parameter
// crosses by value, so its ordinary ABI checks must still be enforced.
#[test]
fn template_codec_keeps_trivial_repr_checks() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                type Payload = crate::Payload;
                #[cxx_arg(name = p, via = tests::Input<Payload, Payload>, scoped)]
                #[cxx_arg(name = n, via = tests::Input<CxxVector<CxxOptional<CxxString>>, u32>, scoped)]
                fn inspect(p: Payload, n: u32) -> Result<()>;
            }
        }
    });
    let header = indoc! {"
        #pragma once
        #include <cstdint>
        #include <optional>
        #include <string>
        #include <vector>
        namespace tests {
        struct Payload { std::int32_t value; };
        template <typename T, typename R> struct Input {
          using Repr = R;
          using Storage = T;
          using Native = const T &;
          static Storage prepare(Repr);
          static Native view(Storage &);
        };
        void inspect(const Payload &, const std::vector<std::optional<std::string>> &);
        } // namespace tests
    "};
    test.write_file("include.h", header);
    test.compile_with_std("c++17").assert_success();
    test.write_file("include.h", &header.replace("value;", "value; ~Payload();"));
    test.compile_with_std("c++17")
        .expect_error_containing("trivially relocatable and trivially destructible");
}

#[test]
fn template_codec_mixes_scoped_and_legacy_cxx11() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            unsafe extern "C++" {
                include!("include.h");
                type Fixed;
                type Movable;
                #[cxx_arg(name = x, via = tests::Borrow<Fixed>, scoped)]
                #[cxx_arg(name = y, via = tests::CxxScoped<i32>)]
                #[cxx_arg(name = z, via = tests::Borrow<Movable>, scoped)]
                #[cxx_return(via = tests::Project<Fixed>)]
                fn select_item(x: UniquePtr<Fixed>, y: i32, z: UniquePtr<Movable>) -> Result<i32>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include <cstdint>
            #include <memory>
            namespace tests {
            struct Fixed {
              explicit Fixed(int);
              Fixed(const Fixed &) = delete;
              Fixed(Fixed &&) = delete;
            };
            struct Movable {
              explicit Movable(int);
              Movable(const Movable &) = delete;
              Movable(Movable &&) noexcept;
            };
            template <typename T> struct Borrow {
              using Repr = std::unique_ptr<T>;
              using Storage = Repr;
              using Native = const T &;
              static Storage prepare(Repr);
              static Native view(Storage &);
            };
            template <typename T> struct CxxScoped {
              using Repr = T;
              using Native = T;
              static Native lift(Repr);
            };
            template <typename T> struct Project {
              using Native = const T &;
              using Repr = std::int32_t;
              static Repr lower(Native);
            };
            const Fixed &select_item(const Fixed &, std::int32_t, const Movable &);
            } // namespace tests
        "},
    );
    test.compile_with_std(if cfg!(target_env = "msvc") {
        "c++14"
    } else {
        "c++11"
    })
    .assert_success();
    test.compile_without_exceptions().expect_error_containing(
        "#[cxx_return] and #[cxx_arg] require C++ exceptions to be enabled",
    );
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

#[test]
fn expected_requires_library_support_only_when_used() {
    cxx_optional_test(
        quote! {
            #[cxx::bridge] mod ffi {
                impl CxxExpected<i32, i32> {}
            }
        },
        "",
    )
    .compile_with_std("c++17")
    .expect_error_containing("CxxExpected requires C++23 and __cpp_lib_expected >= 202202L");
    cxx_optional_test(
        quote! {
            #[cxx::bridge] mod ffi {
                extern "Rust" {
                    fn round_trip(arg: Result<(), Arc<i32>>) -> Result<(), Arc<i32>>;
                }
                impl CxxDeque<CxxList<i32>> {}
            }
        },
        "",
    )
    .compile_without_exceptions()
    .assert_success();
}

fn cxx_expected_ref_test() -> cpp_compile::Test {
    cpp_compile::Test::new(quote! {
        #[cxx::bridge]
        mod ffi {
            extern "Rust" {
                fn inspect(value: &CxxExpected<i32, u32>) -> bool;
            }
        }
    })
}

#[test]
fn test_cxx_expected_ref_rejected_in_cxx17() {
    cxx_expected_ref_test()
        .compile_with_std("c++17")
        .expect_error_containing("CxxExpected requires C++23 and __cpp_lib_expected >= 202202L");
}

#[test]
fn test_cxx_expected_skips_header_before_cxx23() {
    let test = cxx_expected_ref_test();
    // If the generator includes this header, the feature check will miss the error.
    test.write_file("expected", "#define __cpp_lib_expected 202202L\n");
    for std in ["c++17", "c++20"] {
        test.compile_with_std(std).expect_error_containing(
            "CxxExpected requires C++23 and __cpp_lib_expected >= 202202L",
        );
    }
}

#[test]
fn test_cxx_expected_ref_compiles_in_cxx23() {
    // MSVC spells its C++23 mode /std:c++23preview.
    let std = if cfg!(target_env = "msvc") {
        "c++23preview"
    } else {
        "c++23"
    };
    cxx_expected_ref_test()
        .compile_with_std(std)
        .assert_success();
}

/// Compiles and runs a C++ program against the complete runtime header
/// extracted from include/cxx.h.
fn compile_and_run_cpp_header(name: &str, source: &str) -> String {
    let temp = tempfile::TempDir::new().unwrap();
    let root = temp.path();
    let rust_dir = root.join("rust");
    std::fs::create_dir_all(&rust_dir).unwrap();
    std::fs::write(rust_dir.join("cxx.h"), include_str!("../include/cxx.h")).unwrap();
    let source_path = root.join("probe.cpp");
    std::fs::write(&source_path, source).unwrap();
    let exe = root.join(if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    });

    let mut build = cc::Build::new();
    build
        .include(root)
        .cpp(true)
        .opt_level(2)
        .host(target_tuple::TARGET)
        .target(target_tuple::TARGET);
    let msvc = build.get_compiler().is_like_msvc();
    // MSVC has no C++11 mode; other compilers verify the strict C++11 path.
    build.std(if msvc { "c++14" } else { "c++11" });
    let mut command = build.get_compiler().to_command();
    command.current_dir(root);
    if msvc {
        command.arg("/EHsc");
        command.arg(&source_path);
        command.arg(format!("/Fe:{}", exe.display()));
    } else {
        command.arg(&source_path);
        command.arg("-o");
        command.arg(&exe);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "C++ compile failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let output = std::process::Command::new(&exe).output().unwrap();
    assert!(
        output.status.success(),
        "C++ run failed: status={:?} stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn test_shared_enum_alias_in_result_and_option_compiles() {
    let test = cpp_compile::Test::new(quote! {
        #[cxx::bridge(namespace = "tests")]
        mod ffi {
            enum Value {
                Zero,
                One,
            }

            unsafe extern "C++" {
                include!("include.h");
                #[cxx_name = "Alias"]
                type Value;
                fn round_trip(value: Result<Value, Value>) -> Result<Value, Value>;
                fn maybe(value: Option<Value>) -> Option<Value>;
            }
        }
    });
    test.write_file(
        "include.h",
        indoc! {"
            #pragma once
            #include \"rust/cxx.h\"
            #include <cstdint>
            namespace tests {
            enum class Value : std::uint8_t {
              Zero = 0,
              One = 1,
            };
            using Alias = const Value;
            using Carrier = rust::Result<Alias, Alias>;
            Carrier round_trip(Carrier value) noexcept;
            rust::Option<Alias> maybe(rust::Option<Alias> value) noexcept;
            } // namespace tests
        "},
    );
    test.compile_with_std("c++14").assert_success();
}

const CONST_CARRIER_PROBE: &str = indoc! {r#"
            #include "rust/cxx.h"
            #include <cstdint>
            #include <type_traits>
            #include <utility>

            enum class Value : std::uint8_t { Zero = 0, One = 1, Two = 2 };
            using Alias = const Value;

            struct Holder {
              std::int32_t value;
              Holder(std::int32_t v) noexcept : value(v) {}
              Holder(const Holder &) noexcept = default;
              Holder(Holder &&) noexcept = default;
              Holder &operator=(const Holder &) noexcept = default;
              Holder &operator=(Holder &&) noexcept = default;
              ~Holder() noexcept {}
            };
            using ConstHolder = const Holder;

            static_assert(std::is_standard_layout<rust::Arc<Alias>>::value,
                          "rust::Arc must have standard layout");
            static_assert(std::is_standard_layout<rust::Weak<Alias>>::value,
                          "rust::Weak must have standard layout");
            static_assert(sizeof(rust::Arc<Alias>) == 2 * sizeof(void *),
                          "rust::Arc must contain exactly two pointers");
            static_assert(sizeof(rust::Weak<Alias>) == 2 * sizeof(void *),
                          "rust::Weak must contain exactly two pointers");
            static_assert(alignof(rust::Arc<Alias>) == alignof(void *),
                          "rust::Arc must align like a pointer");
            static_assert(alignof(rust::Weak<Alias>) == alignof(void *),
                          "rust::Weak must align like a pointer");

            int main() {
              using R = rust::Result<Alias, Alias>;
              R ok = R::ok(Value::One);
              if (!ok.is_ok() || ok.is_err() || ok.value() == nullptr ||
                  ok.error() != nullptr || *ok.value() != Value::One) {
                return 1;
              }
              R moved(std::move(ok));
              if (!moved.is_ok() || moved.value() == nullptr ||
                  *moved.value() != Value::One) {
                return 2;
              }
              if (ok.is_ok() || ok.is_err() || ok.value() != nullptr ||
                  ok.error() != nullptr) {
                return 3;
              }
              R err = R::err(Value::Two);
              if (!err.is_err() || err.value() != nullptr ||
                  err.error() == nullptr || *err.error() != Value::Two) {
                return 4;
              }
              R assigned = R::ok(Value::Zero);
              assigned = std::move(err);
              if (!assigned.is_err() || assigned.error() == nullptr ||
                  *assigned.error() != Value::Two || err.is_err() ||
                  err.is_ok()) {
                return 5;
              }

              rust::Option<Alias> opt(Value::One);
              if (!opt.is_some() || opt.as_ref() == nullptr ||
                  *opt.as_ref() != Value::One) {
                return 6;
              }
              rust::Option<Alias> opt_moved(std::move(opt));
              if (!opt_moved.is_some() || opt.is_some() ||
                  opt.as_ref() != nullptr) {
                return 7;
              }
              if (opt_moved.as_mut() == nullptr ||
                  *opt_moved.as_mut() != Value::One) {
                return 8;
              }
              opt_moved.reset();
              if (opt_moved.is_some() || opt_moved.as_ref() != nullptr) {
                return 9;
              }

              using RH = rust::Result<ConstHolder, ConstHolder>;
              RH holder = RH::ok(Holder(7));
              if (!holder.is_ok() || holder.value() == nullptr ||
                  holder.value()->value != 7) {
                return 10;
              }
              RH holder_moved(std::move(holder));
              if (!holder_moved.is_ok() || holder_moved.value() == nullptr ||
                  holder_moved.value()->value != 7 || holder.is_ok() ||
                  holder.is_err()) {
                return 11;
              }
              rust::Option<ConstHolder> opt_holder(Holder(9));
              if (!opt_holder.is_some() || opt_holder.as_ref() == nullptr ||
                  opt_holder.as_ref()->value != 9) {
                return 12;
              }
              rust::Option<ConstHolder> opt_holder_moved(std::move(opt_holder));
              if (!opt_holder_moved.is_some() || opt_holder.is_some()) {
                return 13;
              }

              rust::Result<std::int32_t, std::int32_t> normal =
                  rust::Result<std::int32_t, std::int32_t>::ok(7);
              rust::Result<std::int32_t, std::int32_t> normal_moved(
                  std::move(normal));
              if (!normal_moved.is_ok() || normal_moved.value() == nullptr ||
                  *normal_moved.value() != 7) {
                return 14;
              }
              rust::Option<std::int32_t> normal_opt(5);
              if (!normal_opt.is_some() || normal_opt.as_ref() == nullptr ||
                  *normal_opt.as_ref() != 5) {
                return 15;
              }
              return 0;
            }
        "#};

#[test]
fn test_const_carrier_and_arc_layout_run() {
    let output = compile_and_run_cpp_header("const_carrier", CONST_CARRIER_PROBE);
    assert_eq!(output, "");
}
