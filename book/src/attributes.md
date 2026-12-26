{{#title Attributes — Rust ♡ C++}}
# Attributes

## namespace

The top-level cxx::bridge attribute macro takes an optional `namespace` argument
to control the C++ namespace into which to emit extern Rust items and the
namespace in which to expect to find the extern C++ items.

```rust,noplayground
#[cxx::bridge(namespace = "path::of::my::company")]
mod ffi {
    extern "Rust" {
        type MyType;  // emitted to path::of::my::company::MyType
    }

    extern "C++" {
        type TheirType;  // refers to path::of::my::company::TheirType
    }
}
```

Additionally, a `#[namespace = "..."]` attribute may be used inside the bridge
module on any extern block or individual item. An item will inherit the
namespace specified on its surrounding extern block if any, otherwise the
namespace specified with the top level cxx::bridge attribute if any, otherwise
the global namespace.

```rust,noplayground
#[cxx::bridge(namespace = "third_priority")]
mod ffi {
    #[namespace = "second_priority"]
    extern "Rust" {
        fn f();

        #[namespace = "first_priority"]
        fn g();
    }

    extern "Rust" {
        fn h();
    }
}
```

The above would result in functions `::second_priority::f`,
`::first_priority::g`, `::third_priority::h`.

## rust\_name, cxx\_name

Sometimes you want the Rust name of a function or type to differ from its C++
name. Importantly, this enables binding multiple overloads of the same C++
function name using distinct Rust names.

```rust,noplayground
#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        #[rust_name = "i32_overloaded_function"]
        fn cOverloadedFunction(x: i32) -> String;
        #[rust_name = "str_overloaded_function"]
        fn cOverloadedFunction(x: &str) -> String;
    }
}
```

The `#[rust_name = "..."]` attribute replaces the name that Rust should use for
this function, and an analogous `#[cxx_name = "..."]` attribute replaces the
name that C++ should use.

Either of the two attributes may be used on extern "Rust" as well as extern
"C++" functions, according to which one you find clearer in context.

The same attribute works for renaming functions, opaque types, shared
structs and enums, and enum variants.

## Self

Indicates the name of the type in which to place a [Rust associated function] or
[C++ static member function].

[Rust associated function]: extern-rust.md#associated-functions
[C++ static member function]: extern-c++.md#functions-and-member-functions

```rust,noplayground
#[cxx::bridge]
mod ffi {
    extern "Rust" {
        type RustType;

        #[Self = "RustType"]
        fn member();  // callable from C++ as `RustType::member()`
    }

    unsafe extern "C++" {
        type CppType;

        #[Self = "CppType"]
        fn member();  // callable from Rust as `CppType::member()`
    }
}
```

## cxx\_template, cxx\_instance

A type in a bridge names exactly one C++ type, so a class template cannot be
declared as one. Instead, declare the template to say how many type parameters
it takes, and give a name to each instance of it that the bridge uses.

```rust,noplayground
#[cxx::bridge(namespace = "demo")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/types.hpp");

        type Node;

        #[cxx_template]
        type Handle<T>;

        #[cxx_instance(Handle<Node>)]
        type NodeHandle;

        fn inspect(handle: &NodeHandle) -> u32;
        fn make_handle() -> UniquePtr<NodeHandle>;
    }
}
```

`NodeHandle` is a local Rust name for the C++ type `demo::Handle<demo::Node>`.
The header does not need to declare anything under that name: the generated C++
spells the type as the template expression, and it is the C++ compiler that
checks that the instance exists. A `#[cxx_template]` declaration on its own
introduces no type, so `Handle` cannot be used where a type is expected.

An instance is an opaque C++ type like any other: it can be borrowed, pinned,
and owned through `UniquePtr`. Instances may be arguments of other instances,
as in `#[cxx_instance(Handle<Handle<Node>>)]`. Only types can be template
arguments, and only instances can cross the bridge: an instance cannot be
passed by value, have member functions called on it, or be held in a
`SharedPtr`, `WeakPtr` or `CxxVector`.

An instance is identified by the C++ names of its template and its arguments,
not by the local names, so another bridge module can refer to it under names
of its own. It declares the template and the instance again, and names the
type introduced by the first module as the target of the declaration:

```rust,noplayground
#[cxx::bridge(namespace = "demo")]
mod other {
    unsafe extern "C++" {
        include!("demo/types.hpp");

        #[cxx_name = "Node"]
        type Element;

        #[cxx_name = "Handle"]
        #[cxx_template]
        type Holder<T>;

        #[cxx_instance(Holder<Element>)]
        type NodeHolder = crate::ffi::NodeHandle;
    }
}
```
