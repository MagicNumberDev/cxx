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

## cxx\_return

A C++ function may return a native type that the bridge does not expose, as
long as a codec turns it into a type the bridge can carry. `#[cxx_return]`
names both the native return type and the codec; the Rust signature declares
only the type the bridge carries.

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

        #[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
        fn lookup(id: u32) -> Result<SharedPtr<Node>>;
    }
}
```

The C++ function keeps its own signature, `Handle<Node> lookup(u32)`, and the
generated shim calls it through a pointer to that exact signature, so overloads
are selected by the native types. It then calls the codec's `lower` to obtain
the bridge's return type, `std::shared_ptr<Node>`. `native` and `via` are
checked against the codec's `Native` and `Repr` and the signature of `lower` at
compile time:

```cpp
struct NodeCodec {
    using Native = demo::Handle<demo::Node>;
    using Repr = std::shared_ptr<demo::Node>;
    static Repr lower(Native value);
};
```

`#[cxx_return]` is only allowed on functions declared in an `extern "C++"`
block. The function must return `Result` of an owning type: `SharedPtr`,
`UniquePtr`, `Box` or `Vec`. The native call and `lower` run in the bridge's
exception handler, so the function must return `Result` and C++ exceptions must
be enabled; the bridge does not compile without them. As with any other
`Result`-returning function, the handler catches `std::exception` only, and an
exception of another type terminates the program.

## cxx\_arg

The reverse of `#[cxx_return]`: a C++ function may take a native type that the
bridge does not expose, with a codec that turns the bridge argument into it.
`#[cxx_arg]` names the argument, the native type and the codec; the Rust
signature declares only the type the bridge carries.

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

        #[cxx_arg(name = "node", native = NodeHandle, via = "demo::NodeCodec")]
        fn save(node: SharedPtr<Node>) -> Result<()>;
    }
}
```

The C++ function keeps its own signature, `void save(Handle<Node>)`, and the
generated shim calls it through a pointer to that exact signature, so overloads
are selected by the native types. Before the call, the codec's `lift` turns the
bridge argument into the native type:

```cpp
struct NodeCodec {
    using Native = demo::Handle<demo::Node>;
    using Repr = std::shared_ptr<demo::Node>;
    static Native lift(Repr value);
};
```

`name` must match one of the function's arguments; the receiver cannot be
converted. `native` and `via` are checked against the codec's `Native` and
`Repr` and the signature of `lift` at compile time. The attribute is only
allowed on functions declared in an `extern "C++"` block, the argument must be
an owning type (`SharedPtr`, `UniquePtr`, `Box` or `Vec`), and the function
must return `Result` with C++ exceptions enabled, like `#[cxx_return]`.

Arguments that move out of Rust, including any `UniquePtr` or `Box` passed as a
raw pointer and any `SharedPtr` or Rust container passed indirectly, are first
taken over into named C++ owners. Only then are the `lift` conversions run, in
argument declaration order, inside the exception handler. A `lift` that throws
therefore leaves the target function uncalled and every taken-over argument
released. A `SharedPtr` argument is moved into `lift` with its original control
block; it is never rebuilt from the raw pointer. Different converters with the
same `Repr` are not merged: each declaration calls the codec named in its own
`#[cxx_arg]`, so they may apply different null policies.

### Callback arguments

Omitting `native` declares a callback argument: the argument must be
`Box<T>` for an opaque `extern "Rust"` type `T`, and the codec's `Native` is
used directly as the C++ parameter type. The shim takes over the box and calls
`Codec::lift(Box<T>)` to produce the native value, such as a `std::function`
that owns the Rust closure:

```rust,noplayground
#[cxx::bridge(namespace = "demo")]
mod ffi {
    extern "Rust" {
        type Transform;

        fn call(transform: &Transform, n: i32) -> i32;
    }

    unsafe extern "C++" {
        include!("demo/callback.hpp");

        #[cxx_arg(name = "transform", via = "demo::TransformFn")]
        fn install(transform: Box<Transform>) -> Result<()>;
        fn invoke_saved(n: i32) -> i32;
        fn clear();
    }
}
```

The codec's `lift` is defined in a C++ source file that includes the generated
header, where `Transform` is complete and `call` is declared:

```cpp
TransformFn::Native TransformFn::lift(TransformFn::Repr value) {
    auto shared = std::make_shared<rust::Box<Transform>>(std::move(value));
    return [shared](std::int32_t n) -> std::int32_t {
        return call(**shared, n);
    };
}
```

Every copy of the resulting `std::function` shares the same `rust::Box` and
its Rust closure; the closure is dropped exactly once, when the last copy is
destroyed. The bridge does not allocate a global table or callback IDs. The
shim checks `Codec::Repr` and that `lift` is callable as
`Codec::Native(Repr)` at compile time, and otherwise applies the same argument
takeover and exception rules as a native argument. A panic in the callback or
in a captured destructor terminates the process rather than unwinding across
the FFI boundary.
