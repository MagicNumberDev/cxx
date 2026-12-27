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
as in `#[cxx_instance(Handle<Handle<Node>>)]`. Type arguments can also
include scalars, `CxxString` and nested native constructors such as
`#[cxx_instance(Handle<CxxVector<CxxOptional<i32>>>)]`. The bridge resolves
these names to the qualified C++ type and its ordered arguments before
checking for duplicate instances. Rust `String` and types with erased
lifetime parameters are rejected. Instances can be targets of `SharedPtr`
and `WeakPtr` as well as vector and optional elements. Use a free function
taking a reference for member access. Opaque instances cannot cross the
bridge by value. A shared struct or enum cannot also
name a template instance. The fully expanded type is limited to 16 template
levels and 4096 nodes, counting repeated uses of a named argument separately.

Bridges using a template instance, a codec or `CxxOptional<T>` automatically
include `rust/cxx.h` in both generated files and check its extension protocol
version. Put the matching header on the include path. SDK headers need not
include it. The check covers the header only. Pin the macro, generator,
build helper, header and runtime to the same Git revision. When upgrading,
regenerate the bridge and rebuild both sides. The fork's extension protocol
can change independently of the upstream bridge ABI.

Protocol 2 replaces protocol 1 for named instances and native optional
operations, including the precompiled standard elements. Regenerate all bridges
and rebuild the macro, header and runtime together. Old private optional
symbols are no longer provided. Existing upstream vector operations retain
their names and calling conventions.

A borrowed native composition such as `&CxxVector<CxxOptional<Node>>`
provides `len`, `capacity`, `is_empty`, `get` and `iter`. `as_ref` on the
optional borrows the existing object. These operations require neither move
construction nor ownership of `Node`. Access to a nested vector alone does
not authorize `reserve`, `push`, `pop` or a pinned mutable element projection.
`std::vector<bool>` cannot provide an addressable `bool` element.

Both orders of nesting, repeated constructors and deeper mixtures use the
same declaration syntax. `CxxOptional<SharedPtr<Node>>` preserves three
states. An empty optional yields `None`, an engaged null pointer yields
`Some(ptr)` with `ptr.is_null()`, and a populated pointer can be borrowed.
The projection leaves the reference count unchanged.

Pointers stored inside another native object are borrowed in place. Write
`CxxVector<UniquePtr<Node>>` in the bridge. `get(i)` returns an optional
reference to an opaque `cxx::memory::PtrRef`. For unique and shared pointers,
`is_null`, `as_ptr` and `as_ref` inspect the stored pointer. Keep the native
owner, the pointer and its pointee stable for the duration of the borrow,
including when C++ uses an aliasing `shared_ptr`. A nested weak pointer only
exposes `expired()`. A live observation does not extend the target's lifetime.
The bridge generates no deleter, clone or raw ownership constructor for a
pointer used only through these views. Request a separate owning handle from
C++ to retain an object after the borrow ends.

Rust infers a zero-sized operation marker for pointer targets that are
compositions. Existing upstream pointer types use the default marker. For a
custom `Node`, a protocol 1 Rust annotation `UniquePtr<CxxOptional<Node>>`
outside the bridge becomes `UniquePtr<CxxOptional<Node>, Node>`. Within the
bridge, keep the one-argument syntax. Prefer type inference for returned
pointers, especially for expressions made entirely of standard types. Each
such specialization has one defining bridge. In another bridge, write
`#[cxx_reuse(owner::ffi)] impl CxxVector<CxxOptional<i32>> {}` to reuse the
owner's operations. For a named leaf, use the existing checked external type
alias and request the operations in its defining module.

### Composing a downstream class template

Give each closed specialization that crosses the bridge a name. Ordinary
free functions can project a child from its parent. For example, the
`consumer/src/window.rs` bridge uses the following declarations.

```rust,ignore
#[cxx_template]
type Window<T>;
#[cxx_instance(Window<CxxVector<CxxOptional<Cell>>>)]
type Page;
#[cxx_instance(Window<Page>)]
type Book;
fn shelf() -> UniquePtr<CxxVector<CxxOptional<Book>>>;
#[cxx_name = "selected"]
fn page(book: &Book) -> &Page;
#[cxx_name = "selected"]
fn column(page: &Page) -> &CxxVector<CxxOptional<Cell>>;
```

The C++ function template `selected(const Window<T>&)` returns `const T&`.
Its Rust declarations tie the lifetime of each result to its input. The
binding author must ensure that `selected` returns a stable subobject.
`Page` and `Book` are local Rust names. The generated signatures and
operation symbols use the fully expanded `Window` specializations.

### Requesting vector growth

In the defining bridge, request growth separately from borrowed access.

```rust,ignore
#[cxx_reserve]
impl CxxVector<CxxOptional<Ticket>> {}
```

`unsafe { vector.as_mut().try_reserve(additional) }` on a pinned mutable
vector returns `Result<(), cxx::vector::ReserveError>`. Both capacity overflow
and a C++ exception leave the vector unchanged. The generated operation
requires C++ exceptions and `is_nothrow_move_constructible` for the element.
This conservative requirement excludes throwing moves even if copying would
work. A bridge without the attribute instantiates neither the operation nor
its checks. The original `VectorElement` API is unchanged for upstream types.

The caller must exclude reentrancy and other aliases, and ensure no pin or
address-dependent invariant will be broken by relocation. Exclusive access
to a vector does not permit pinning each element. The `consumer/src/mutation.rs`
example uses a private `RefCell` owner to reject reentrant mutation. Explicit
C++ functions update and replace an element in place, construct a replacement
before committing it, and use RAII to clean up partial construction.

For non-template types passed by value, `rust::IsRelocatable` keeps the
upstream default of trivial move construction and destruction. Defining
`CXXBRIDGE1_STRICT_RELOCATABILITY` consistently across all translation units
also checks `__builtin_is_cpp_trivially_relocatable` on Clang where available.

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

Use `#[cxx_return]` when the C++ return type differs from the value Rust
receives. In `consumer/src/templates.rs`, `make_native_handle` returns a
`demo::Handle<demo::Node>`. The generated shim calls `NodeCodec::lower` to
produce the `std::shared_ptr<demo::Node>` that crosses the bridge.

```rust,ignore
#[cxx_template]
type Handle<T>;

#[cxx_instance(Handle<Node>)]
type NodeHandle;

#[cxx_return(native = NodeHandle, via = "demo::NodeCodec")]
fn make_native_handle(id: usize) -> Result<SharedPtr<Node>>;
```

Use an `unsafe extern "C++"` block in namespace `demo`. Include
`"demo/types.hpp"` and declare `type Node;` there. The header declares a
return-only codec in that namespace.

```cpp
struct NodeCodec {
  using Native = Handle<Node>;
  using Repr = std::shared_ptr<Node>;
  static Repr lower(Native value);
};
```

Both codec attributes require an `extern "C++"` function, C++ exceptions
and an outer [Result](binding/result.md). The shim selects the exact native
overload and checks the codec's `Native`, `Repr` and conversion signature.
The default handler maps `std::exception` to `Err`. Translate other exceptions
in C++ before they reach the boundary.

For a template, write `via` without quotes. In `consumer/src/open_codec.rs`,
`Item` is the bridge name for `open_codec::model::Parcel`.

```rust,ignore
#[cxx_return(via = rust::codec::OptionalOwned<Item>)]
fn make_item(id: i32) -> Result<UniquePtr<Item>>;
```

Qualify the codec, including any nested codec. Use bridge names for native
arguments. Plain and quoted paths still work for a non-template codec or
C++ alias. See [Specifying a codec template](extension-codecs.md#specifying-a-codec-template).

## cxx\_arg

Use one `#[cxx_arg]` per converted argument. `name` identifies the Rust
parameter and cannot select the receiver. In the same bridge, `NodeArgCodec`
provides only `static Native lift(Repr)`. It turns the shared pointer into a
`Handle<Node>` before the call. Use `Result<()>` for a `void` target.

```rust,ignore
#[cxx_arg(name = "handle", native = NodeHandle, via = "demo::NodeArgCodec")]
fn save_native_handle(handle: SharedPtr<Node>) -> Result<()>;
```

For either attribute, `native = NodeHandle` names a type in the bridge and
requires `SharedPtr`, `UniquePtr`, `Box` or `Vec` as the outer representation.
Omit `native` to use the codec's `Native` and allow other supported values
such as scalars, `String`, owned shared structs and `Option<T>`. `Native` may
be a value or an lvalue reference. A reference must remain valid for every
use. The bridge rejects `T&&` and borrowed representations, including borrows
visible through fields, aliases and nested containers. Each argument uses
its own codec even when two share a `Repr`. Moving a `SharedPtr` into `lift`
preserves the original control block.

### Callback arguments

In `consumer/src/templates.rs`, `Closure` is an opaque Rust type. The codec
in `consumer/src/demo.cc` turns its box into an owning `std::function`.

```rust,ignore
#[cxx_arg(name = "closure", via = "demo::ClosureFn")]
fn install_closure(closure: Box<Closure>) -> Result<()>;
fn invoke_closure(n: i32) -> Result<i32>;
fn clear_closure();
```

```cpp
ClosureFn::Native ClosureFn::lift(ClosureFn::Repr value) {
  auto shared = std::make_shared<rust::Box<Closure>>(std::move(value));
  return [shared](std::int32_t n) -> std::int32_t {
    return call_closure(**shared, n);
  };
}
```

`Closure::new` requires `Fn(i32) -> i32 + Send + Sync + 'static`. All copies
share one box. Its last release drops the closure on the releasing thread.
Copy the current callable under the slot's lock, then unlock before calling
it or dropping a replaced target. Both operations can reenter. See
[Choosing a callback lifetime](extension-codecs.md#choosing-a-callback-lifetime)
for borrowed captures and retained `Arc` callbacks.

### Codec lifetime contract

C++ `[expr.call]` makes the destruction time of a by-value `lift(Repr)`
parameter implementation-defined. It is destroyed either when `lift` exits
or at the end of the full-expression containing the call, and no later.
Consider a codec that returns a view into storage owned solely by the
parameter.

```cpp
struct Observe {
    using Native = Ticket;                 // a view-like token
    using Repr = std::unique_ptr<Owner>;
    static Native lift(Repr owner) {
        return Native{owner.get()};        // dangling by the target call
    }
};
```

The generated shim initializes a local `Native` with `lift` in one statement
and calls the target in a later statement. By then `owner` has released the
object it alone owned. The `Ticket` still exists, but its pointer dangles.
Moving ownership into `Native` instead keeps the object alive.

The same risk applies to views into buffers owned solely by a `rust::String`
or `rust::Vec` parameter. A `rust::Slice` only borrows its elements. Destroying
the slice leaves their storage under the control of its original owner. Keep
that storage alive and stable for every use of the view. The same lifetime
rule applies when `lower` returns a view into a temporary native object.

For call-local views, add `scoped` after `via` on each borrowing argument.
Only this flag selects `prepare` and `view`. It takes no value and cannot
appear on `#[cxx_return]`. In `consumer/src/templates.rs`, `TextCodec` owns
the backing string through the target call and copies the result in `lower`.

```rust,ignore
#[cxx_arg(name = "text", via = "demo::TextCodec", scoped)]
#[cxx_return(via = "demo::TextCodec")]
fn scoped_text(text: String) -> Result<String>;
```

The shim takes over all transferred inputs before any conversion. It runs
`lift` or `prepare` in parameter order, builds views from the final storage,
calls the target and converts the result before releasing storage. For a
scoped call, the result returned to Rust must not borrow from call-local
storage. The C++ target may return a reference if `lower` converts it to an
owned value before that storage is released. A handwritten shim
such as `observe_safe` must preserve the same lifetime. If the target retains
a view, keep its owner alive and stable through the last use. If that is
impossible, do not pass a temporary view. See
[Keeping a view alive for one call](extension-codecs.md#keeping-a-view-alive-for-one-call).

## Optional values

For a C++17 function taking or returning `std::optional<T>` by value, choose
how to represent absence in Rust. `rust::codec::Optional<C>` converts the
payload through `C` and keeps an explicit `Option` layer. `OptionalOwned<T>`
uses a null `UniquePtr<T>` for absence. `UniqueValue<std::optional<T>>`
requires a non-null owner of the optional itself, even when it is empty.
See [Choosing an optional representation](extension-codecs.md#choosing-an-optional-representation).

A custom codec can use an owned shared struct. In `consumer/src/templates.rs`,
`OptInt` carries a presence flag and an initialized `i32` even when absent.

```rust,ignore
#[cxx_return(via = "demo::OptIntCodec")]
#[cxx_arg(name = "value", via = "demo::OptIntCodec")]
fn roundtrip_opt_int(value: OptInt) -> Result<OptInt>;
```

Convert the value explicitly. Never assume `std::optional` shares a layout
with the bridge representation. An absent `std::optional<std::shared_ptr<T>>`
and a present null pointer need separate states. Use an explicit tag in your
codec. For `std::optional<T&>`, see [Native C++ references](#native-c-references).

## Borrowing `std::optional<T>`

Compile the bridge as C++17 or later and enable the `c++17` or `c++20` feature
of `cxx` for standard elements. A bridge declaration such as
`fn number(self: &Store) -> &CxxOptional<i32>` binds a native
`const std::optional<std::int32_t>&`. Use `is_some()`, `is_none()` and
`as_ref()` to inspect the original storage. `CxxString` exposes bytes, which
need not be UTF-8. An opaque C++ element need not be copyable or movable.

The owner must keep the container and its element alive and stable throughout
the borrow, including across callbacks. Exclude concurrent writes and resets
through C++ aliases. Return an owned snapshot if this cannot be guaranteed.
`Option<&T>` cannot reconstruct the native container. Use a codec for by-value
conversion. For aliases, put `impl CxxOptional<Node> {}` in the bridge defining
`Node` and share that type across modules. Choose one spelling per native type.
The checker rejects a matching named instance in the same bridge, but cannot
see unrelated modules or resolve arbitrary C++ typedefs.

Use `Result<UniquePtr<CxxOptional<Node>>>` for a throwing C++ factory that
returns `std::unique_ptr<std::optional<Node>>`. `owner.as_ref()` checks the
pointer. `owner.as_ref().and_then(|opt| opt.as_ref())` flattens the two
absence states only if that is intended. For a type shared across bridges,
request `impl UniquePtr<CxxOptional<Node>> {}` alongside the element impl in
the defining bridge. Moving a handle preserves the element address. Dropping
it destroys the container and any live element. This grants no right to move
an element out of its storage.

The isolated `consumer/optional-ref` example requires the C++26 library
feature `__cpp_lib_optional >= 202506L` after including `<optional>`. The
native function still takes and returns `std::optional<const int32_t&>` by
value. A synchronous shim transports nullable pointers to the real owners.
Copies may alias and assignment may rebind. Even a const wrapper around a
mutable reference permits writes through that reference. No exclusive Rust
borrow follows from ownership of the wrapper. This example requires no
change to the normal C++17 consumer or to the bridge ABI.

## Native strings and views

| C++ code unit | Rust code unit | Opaque owner target | Borrowed value |
| --- | --- | --- | --- |
| `char` | `c_char` | `CxxString` | `CxxStringView<'a>` |
| `char8_t` | `CxxChar8` | `CxxU8String` | `CxxU8StringView<'a>` |
| `char16_t` | `CxxChar16` | `CxxU16String` | `CxxU16StringView<'a>` |
| `char32_t` | `CxxChar32` | `CxxU32String` | `CxxU32StringView<'a>` |
| `wchar_t` | `CxxWChar` | `CxxWString` | `CxxWStringView<'a>` |

`CxxBasicString<C>` and `CxxBasicStringView<'a, C>` select the corresponding
row. Borrow an owner through `&`, or hold a `UniquePtr` or `SharedPtr`.
`as_units()` borrows the entire buffer, including embedded zeros and excluding
the terminator. `as_view()` ties the view to the borrow of the owner.

```rust,ignore
fn own16(v: CxxU16StringView<'_>) -> Result<UniquePtr<CxxU16String>>;
fn borrow16<'a>(s: &'a CxxU16String) -> CxxU16StringView<'a>;
```

Views require C++17. For `char8_t` strings use C++20 with the `c++20`
feature of `cxx`. Wide units require native `wchar_t` with the target width
(16 bits on Windows and 32 bits elsewhere). No encoding is assumed for them.
Use `to_str()` to validate bytes, and the UTF-16 or UTF-32 decoding functions
to handle malformed code units explicitly.

The bridge copies the pointer and code-unit count. The C++ shim constructs or
decomposes the STL view. Keep the underlying storage alive and stable for the
entire borrow, including across callbacks. A copied view cannot extend that
lifetime. Foreign functions must never retain a short-lived input. Return a
view tied to an input borrow or backed by static storage. Native view objects
cannot be projected directly as Rust references or embedded in shared structs.

## Moving Rust optional values

Write `Option<T>` at a function boundary to pass `rust::Option<T>` by value.
`rust::Option<T>()` creates an empty value. `rust::Option<T>(std::move(x))`
constructs the present alternative. Use `is_some()`, `as_ref()`, `as_mut()`
and `reset()` on the C++ side. Moving an option empties the source. A present
null smart pointer and an absent value remain distinct, as do `None` and
`Some(None)`. The shim tracks the active payload independently of Rust's
internal layout. Only the active payload is destroyed, including on failure.

Use owned payloads such as integers, `String`, `Vec<u8>`, `Box<T>` or
`UniquePtr<T>`. The bridge rejects direct references to a Rust `Option`,
borrowed views as payloads and layout-dependent uses in shared structs.
`Result<Option<T>>` keeps the exception channel separate. For an existing
`std::optional<T>` use `&CxxOptional<T>`.

## One span type with two borrow permissions

`CxxSpan<&'a [T]>` binds `std::span<const T>` and `CxxSpan<&'a mut [T]>`
binds `std::span<T>` in C++20. The latter consumes an exclusive slice borrow
and cannot be copied. Only a matching exclusive input can supply a safe mutable
return. `let mut` on the binding cannot grant access to immutable elements.

Construct a view with `CxxSpan::from(&data[..])` or
`CxxSpan::from(&mut data[..])`. Index the view directly and call `into_inner()`
to recover the slice. These bindings require the C++ implementation to uphold
Rust slice validity and aliasing for the entire borrow, including during reentry.

## Native C++ references

Use `CxxRef<'a, T>` for a native `T const&` and `CxxMut<'a, T>` for a
native `T&` that may alias other handles. Both are non-null, non-owning,
copyable capabilities. Neither can be dereferenced in Rust or sent across
threads. `handle.as_const()` drops write permission for that copy only.

A const method returning independently writable storage requires `unsafe fn`
on the method itself, even inside `unsafe extern "C++"`. The receiver and
target must be distinct opaque C++ types. In `consumer/src/references.rs`,
`getInventory() const` returns a reference to a stable `mutable` subobject.

```rust,ignore
#[cxx::bridge(namespace = "access_test")]
mod ffi {
    unsafe extern "C++" {
        include!("demo/references.hpp");
        type Inventory;
        type Player;
        fn player() -> Result<UniquePtr<Player>>;
        #[cxx_name = "getInventory"]
        unsafe fn inventory<'a>(self: &'a Player) -> CxxMut<'a, Inventory>;
        fn clear(self: CxxMut<'_, Inventory>);
        fn size(self: CxxRef<'_, Inventory>) -> i32;
    }
}
```

```rust,ignore
let player = ffi::player().unwrap();
// SAFETY: User keeps its writable storage alive and stable. Inventory
// operations allow aliases and never replace the storage.
let (a, b) = unsafe { (player.inventory(), player.inventory()) };
ffi::clear(a);
assert_eq!(ffi::size(b.into()), 0);
```

Native receivers become free functions in Rust. C++ selects the exact const
or non-const overload and dispatches virtual methods normally. Check every
alias and possible reentry for the full borrow. If independent write access
cannot be justified, return `CxxRef` or require a writable receiver. This
exception cannot upgrade the receiver itself or a read-only free-function
argument. Native handles cannot justify a safe Rust borrow or view return.
Declare operations requiring callers to exclude conflicts or invalidation
as `unsafe fn`, including native writes to built-in containers. See
[Native permissions and independent projections](native-capabilities.md#native-permissions-and-independent-projections).

`UniquePtr` and `SharedPtr` provide unsafe `cxx_ref` and `cxx_mut` projections
without cloning. Check target lifetime and external aliases, including aliasing
shared pointers. A unique pointer requires a mutable owner borrow to project a
writable credential. A shared pointer's reference count cannot prove exclusivity.

`CxxRef<CxxOptional<T>>` borrows the container. `Option<CxxRef<T>>` passes
`std::optional<T const&>` by value and `Option<CxxMut<T>>` passes
`std::optional<T&>`. These two specializations require `__cpp_lib_optional`
of at least `202506L`. Their ABI uses nullable pointers to the borrowed target.

Use `fn(CxxMut<Event>)` for a scoped function pointer and bind captured Rust
handlers with `for<'a> Fn(CxxMut<'a, Event>)`. Every call gets a fresh borrow.
See `consumer/src/native_events.rs` for reentry and exception cleanup.

## Borrowing collections and records

`&CxxMap<K, V>`, `&CxxUnorderedMap<K, V>`, `&CxxSet<T>` and
`&CxxUnorderedSet<T>` preserve native iteration order. Prefer `for_each` for
one pass. Indexed access visits a linear number of entries. An explicit
`impl CxxMap<K, V> {}` (or the other associative types) enables `unsafe
try_get`. Comparison, hashing, equality and reentrant code must preserve all
borrows. Lookup exceptions use `cxx::Exception`.

Pass Rust `&BTreeMap`, `&HashMap`, `&BTreeSet`, `&HashSet` and `&(T, U)`
as opaque shared views. C++ calls `size()` and `for_each()` on collections,
`get(key)` for explicitly requested lookups, and `get<I>()` on `rust::Tuple`.
Visitors must finish synchronously, preserve the collection and never unwind.

Use `first()` and `second()` on `CxxPair`, `get(i)` on `CxxArray<T, N>`,
and `get::<I, _>()` on `CxxTuple` and `CxxVariant`. Write each alternative
as a separate bridge argument, e.g. `CxxVariant<i32, i32, CxxString>`.
Outside a bridge the Rust type uses one tuple of alternatives. `index()`
returns `None` for a valueless variant. An inactive projection returns `None`.
Only variants require C++17 among these native record types.

### Reading sequences

Borrow `&CxxDeque<T>` or `&CxxList<T>` from C++, or pass `&VecDeque<T>` or
`&LinkedList<T>` from Rust. In both directions the generated `for_each`
visits all elements in one pass, O(n) excluding the callback's own work.
C++ callbacks must be `noexcept`.

Both deques support O(1) `get(i)`. For a valid index in `CxxList`, the C++
shim advances `i` steps from `begin()`. For Rust `LinkedList`, the bridge
calls `iter().nth(i)`. Both list lookups cost O(i). Use `for_each` to
traverse either list. Calling `get(i)` in a loop over all indices costs O(n²).

## Moving Rust `Arc` and `Weak` handles

Pass `Arc<T>` and `Weak<T>` by value as `rust::Arc<T>` and `rust::Weak<T>`
for `T: Send + Sync + 'static`. Moving either C++ handle transfers its count
and clears the source. Never pass a moved-from `rust::Arc` back to Rust.
Rust's `into_arc` panics with `moved-from rust::Arc`.

```cpp
// This counterexample returns a handle with no strong reference.
rust::Arc<Item> bad_return(rust::Arc<Item> source) {
  auto destination = std::move(source);
  return source;  // Wrong. The correct statement is `return destination;`.
}
```

Passing a moved-from `rust::Weak` back to Rust is valid. `into_weak` returns
`Weak::new()`, so `upgrade()` returns `None` even if a strong owner is still
alive. Return the destination to preserve the original weak reference.

## Business results and C++ exceptions

Use `Result<T, E>` for a Rust business result passed by value as
`rust::Result<T, E>`. In `Result<Result<T, E>>` the outer `Result` carries
C++ exceptions and the inner `Result` carries the business outcome.

Borrow a native `std::expected<T, E>` as `&CxxExpected<T, E>`. In addition
to the C++ requirements, the bridge needs two addressable C++ object types
without borrowed lifetimes. `T` and `E` may be the same type. Borrowing
requires neither copying nor moving either object.

C++23 supports `std::expected<void, E>`, but success has no object to borrow.
The bridge therefore does not support `CxxExpected<void, E>` and rejects
`CxxExpected<(), E>`. For this case, expose a C++ shim that reports success
and borrows the error only on failure.

`has_value()` identifies the active branch. `as_ref()` returns
`Result<&T, &E>` by borrowing only that branch, without calling the throwing
`value()`. Keep the container and active object alive at stable addresses
throughout the borrow. C++ aliases and callbacks must not switch branches,
replace the object or perform conflicting writes.

`CxxExpected` requires C++23 and a standard library providing
`__cpp_lib_expected >= 202202L` in `<expected>`. Under C++17 the generated
code reports the following diagnostic.

```text
CxxExpected requires C++23 and __cpp_lib_expected >= 202202L
```
