mod cpp_compile;

use indoc::indoc;
use quote::quote;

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
                #include <functional>
                namespace rust {{
                inline namespace cxxbridge1 {{
                template <typename T>
                class Box;
                }}
                }}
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
