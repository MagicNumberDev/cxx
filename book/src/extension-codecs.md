# Codecs and callbacks

Use a codec when a C++ function takes or returns a different type from the
one Rust passes across the bridge. For direct access to existing storage,
see [Native access and C++ inheritance](native-capabilities.md).

## Converting an owned value

Declare the binding in an `extern "C++"` block. Both `#[cxx_arg]` and
`#[cxx_return]` require an outer [Result](binding/result.md) and C++ exceptions.
Use `Result<()>` for `void`. In `consumer/src/templates.rs`, Rust passes a
`SharedPtr<Node>` to a C++ function taking a `Handle<Node>` by value.

```rust,ignore
#[cxx_arg(name = "handle", native = NodeHandle, via = "demo::NodeArgCodec")]
fn save_native_handle(handle: SharedPtr<Node>) -> Result<()>;
```

The codec declares `Repr` for the exact bridge representation and `Native`
for the C++ signature. Provide `static Native lift(Repr)` for an argument and
`static Repr lower(Native)` for a `#[cxx_return]` conversion. A value passed
to `lift` can be destroyed before the target runs. Any references in its
result must remain valid independently. `Native` cannot be an rvalue reference.

* With `native = NodeHandle`, the bridge checks the named type against
  `Native`. This form requires `UniquePtr`, `SharedPtr`, `Box` or `Vec` as
  the outer representation.
* With just `via`, the codec supplies `Native`. Other supported by-value
  representations include scalars, `String`, owned shared structs and
  `Option<T>`.

Use an owned representation throughout. The bridge checks for borrows in
fields, aliases and containers. Raw pointers and function pointers also fail
this check. For a callback with captures, pass an owned context such as the
`Box<Closure>` in `install_closure`. For borrowed data, use a direct binding
or copy it into owned storage.

## Keeping a view alive for one call

Add `scoped` to each argument whose native value borrows temporary storage.
In `consumer/src/templates.rs`, `demo::TextCodec` keeps a `std::string` alive
while C++ reads a `TextView`. The codec copies the result into a Rust string.

```rust,ignore
#[cxx_arg(name = "text", via = "demo::TextCodec", scoped)]
#[cxx_return(via = "demo::TextCodec")]
fn scoped_text(text: String) -> Result<String>;
```

`scoped_text_kind` uses the unquoted spelling
`#[cxx_arg(name = text, via = demo::TextCodec, scoped)]`. Only the trailing
flag selects `prepare` and `view`. Even a name ending in `CxxScoped` selects
`lift` without it. If the compiler reports a missing `lift` for a codec that
provides `prepare` and `view`, append `, scoped` after `via`. The flag takes
no value and applies only to named arguments. Receivers and `#[cxx_return]`
cannot use it.

1. The shim takes ownership of transferred inputs, then runs ordinary `lift`
   and scoped `static Storage prepare(Repr)` in parameter order.
2. Once all storage is in place, `static Native view(Storage &)` creates each
   view or lvalue reference. Borrow from the final storage only. Keep each
   call's storage separate through reentry. The target must never retain,
   invalidate or asynchronously capture the view.
3. If a return codec is present, `lower` must produce an independent result
   before storage is destroyed. Even with another long-lived input, a scoped
   call cannot return a Rust borrow, view, `CxxRef` or `CxxMut`.

The default bridge catches `std::exception`. Translate other exceptions in
C++ first. Transferring inputs into the shim, transferring the final result
and destroying temporaries must be nonthrowing. On failure, constructed
storage unwinds in reverse order. A failure in `prepare` or `view` skips the
target. A failed `lower` leaves target side effects in place. Check those
before retrying. Use an owned value if the target retains the input.

## Converting standard containers

Include `"rust/cxx_codec.h"` in the header named by `include!` and compile as
C++17 or later. In `consumer/include/demo/container_codec.hpp`, the following
aliases live in `namespace container_codec`.

```cpp
template <typename T>
using List = rust::codec::Vector<rust::codec::Identity<T>>;
using Numbers =
    rust::codec::Optional<rust::codec::Optional<List<std::int32_t>>>;
```

```rust,ignore
#[cxx_arg(name = "values", via = "container_codec::Numbers")]
#[cxx_return(via = "container_codec::Numbers")]
fn reverse_numbers(values: Option<Option<Vec<i32>>>) -> Result<Option<Option<Vec<i32>>>>;
```

The two `Optional` layers preserve `None`, `Some(None)` and `Some(Some(vec![]))`
separately. `Identity` passes a leaf through unchanged, so `rust::String`
remains `rust::String`. For a different native type, provide both `lift` and
`lower`, as `Text` does for `Tracked` in the same header.

`rust::codec::Vector` converts each element, including `std::vector<bool>`
by value. Its Rust `Vec` elements must be supported leaves such as `bool`,
`i32`, `f64` or `String`. The helper cannot produce `Vec<Option<T>>`,
`Vec<Vec<T>>` or `Vec<Box<T>>`. Keep optionality outside the vector only
when it describes the whole collection. For per-element optionality, borrow
the native container or move the whole value as shown below.

## Moving a nested native value

Use `rust::codec::UniqueValue<T>` when C++ takes or returns `T` by value
and the bridge supports `UniquePtr` for that exact type. Apply this codec
to the whole argument or result. Its `std::unique_ptr<T>` representation
cannot be an element of `rust::codec::Vector` or `rust::codec::Optional`.
The example in `consumer/include/demo/container_codec.hpp` keeps move-only
elements in C++.

```cpp
using Nested = std::vector<std::optional<std::vector<Tracked>>>;
using NestedValue = rust::codec::UniqueValue<Nested>;
```

In `consumer/src/container_codec.rs`, Rust passes the owner by value.

```rust,ignore
#[cxx_arg(name = "rows", via = "container_codec::NestedValue")]
#[cxx_return(via = "container_codec::NestedValue")]
fn edit_nested(
    rows: UniquePtr<CxxVector<CxxOptional<CxxVector<Tracked>>>>,
    fail: bool,
) -> Result<UniquePtr<CxxVector<CxxOptional<CxxVector<Tracked>>>>>;
```

`lift` moves the object out of its owner. `lower` allocates a new owner for
the result. End all borrows first and exclude aliases, pins and invariants
that depend on the old address. The header checks `std::vector` and
`std::optional` recursively. Every level must own its data and support
nonthrowing moves and destruction. For a custom leaf, specialize
`IsOwnedNative` at global scope before using the codec, only after verifying
that the moved value survives destruction of its source. Never opt in views
or borrowed pointers.

```cpp
template <>
struct rust::codec::IsOwnedNative<container_codec::Tracked> : std::true_type {};
```

A null owner returns `Err` before the target runs. For an empty vector, use
`ffi::make_nested(true)` and handle the `Result`. A target exception or failed
result allocation also consumes the input. Obtain a fresh owner before retrying.

## Choosing a callback lifetime

Include `"rust/cxx_function.h"`. The examples in `consumer/src/native_events.rs`
and `consumer/src/native_events.cc` use three different contracts.

**Synchronous calls.** A `fn(CxxMut<Event>)` gets a fresh borrow on each call.
For borrowed captures, pass `&Hooks<'_>` and bind a reentrant `Fn` through a
Rust trampoline. In C++, include the generated bridge header before binding it.

```cpp
rust::FunctionScope<Hooks> scope(h);
Event event(scope.bind(on_write));
```

Create, use and destroy the scope on the calling thread. Copies of the bound
function share the borrowed context and may reenter it on that thread. Keep
captures alive through all nested calls and release `RefCell` borrows before
reentry. Scope destruction invalidates every copy. A late or wrong-thread call
throws `std::logic_error` before entering Rust. Keep neither the callback nor
the event borrow after delivery. Copy event data that must outlive the call.

**Retained calls.** Pass an `Arc<Listener>` and a Rust trampoline to
`rust::make_owned_function(std::move(listener), on_notify)`. The consumer uses
these declarations in `extern "Rust"` and `extern "C++"`, respectively.

```rust,ignore
fn on_notify(listener: Arc<Listener>, slot: &Subscription, n: u32) -> Result<u32>;
fn subscribe(listener: Arc<Listener>, fail: bool) -> Result<UniquePtr<Subscription>>;
```

`Listener` must be `Send + Sync + 'static`. Copies share the listener and
each call holds a strong reference. Argument borrows still end with the call.
The last release can run `Drop` on any thread. `notify_copy` sends a separate
`Subscription` to the worker. Cancelling that copy leaves the original active.
`notify_and_release` transfers the owner, so the worker releases the last
capture on both success and error. For a shared slot, copy the active callable
under a lock and unlock before invoking it or destroying a displaced target.
Both invocation and destruction may reenter.

**Calling C++ from Rust.** Bind a concrete `rust::CxxFunction` specialization
as an opaque type behind `UniquePtr`. For example, `NativeFunction` wraps
`rust::CxxFunction<std::uint32_t(std::uint32_t)>`. Keep the owner alive during
`call`. Moving the C++ wrapper to a distinct destination empties the source.
Use `try_clone` for an explicit copy. Value captures copy and shared owners
stay shared. A failed copy leaves the original usable. Bind `call`, `try_clone`
and fallible factories with `Result`. Check `has_value()` for an empty target.
The wrapper guarantees neither thread safety nor reentrancy. Respect the
target's thread requirements when calling, copying and dropping it.

Use a fallible Rust trampoline for recoverable errors. A Rust panic at the
bridge boundary aborts the process.
