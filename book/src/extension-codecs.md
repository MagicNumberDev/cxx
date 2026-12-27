# Codecs and callbacks

A codec converts between the exact C++ target type (`Native`) and the C++
type of a supported bridge value (`Repr`). To borrow an object in place, see
[Native access and C++ inheritance](native-capabilities.md).

## Converting an owned value

Put the codec in a C++ header visible through `include!`. In an `extern "C++"`
block, use `#[cxx_arg]` for an input and `#[cxx_return]` for the result.
Both require C++ exceptions and an outer [Result](binding/result.md). Use
`Result<()>` for a `void` target. User and built-in codecs follow the same
compile-time protocol. No base class, registry or CXX changes are needed.

| Direction | Required static member | When it runs |
| --- | --- | --- |
| Rust to C++ | `static Native lift(Repr)` | Before calling the target |
| C++ to Rust | `static Repr lower(Native)` | After the target returns |
| Temporary input view | `static Storage prepare(Repr)` and `static Native view(Storage&)` | In two stages, selected by `scoped` |

Implement only the directions you use. In `consumer/include/demo/open_codec.hpp`,
`Decode` treats any nonzero unsigned value as true. `Encode` emits zero or one.

```cpp
template <typename T>
struct Decode {
  static_assert(std::is_unsigned_v<T>);
  using Native = bool;
  using Repr = T;
  static Native lift(Repr code) noexcept { return code != 0; }
};
template <typename T>
struct Encode {
  static_assert(std::is_unsigned_v<T>);
  using Native = bool;
  using Repr = T;
  static Repr lower(Native flag) noexcept { return static_cast<Repr>(flag); }
};
```

`Optional` and `Vector` check each element direction on use. In
`consumer/src/open_codec.rs`, `flags` takes and returns a native
`std::optional<std::vector<bool>>`. Rust sends `u16` and receives `u8`.

```rust,ignore
#[cxx_arg(
    name = "values",
    via = rust::codec::Optional<rust::codec::Vector<open_codec::Decode<u16>>>
)]
#[cxx_return(via = rust::codec::Optional<rust::codec::Vector<open_codec::Encode<u8>>>)]
fn flags(values: Option<Vec<u16>>) -> Result<Option<Vec<u8>>>;
```

`Repr` must be an owned bridge value. The checker follows fields, aliases and
nested types for borrows, views, native references, raw pointers and function
pointers. Audit hidden C++ state yourself. `Native` may be a value or an
lvalue reference, never `T&&`. Storage owned solely by a `lift` parameter is
gone by the target call. Move ownership into `Native` or use `scoped`.
See [Attributes](attributes.md#cxx_return) for the optional `native` check.

## Specifying a codec template

Use an unquoted, qualified path for a codec template in `via`. Qualify nested
codecs too. Both `via = "demo::NodeCodec"` and `via = demo::NodeCodec` work
for a plain name or alias. Quoted paths cannot contain template arguments.

Use bridge names for native arguments. `i32` becomes `std::int32_t`,
`CxxString` becomes `std::string` and `CxxVector<T>` becomes `std::vector`
of the resolved `T`. Rust `String` can be a representation but cannot name a
native template argument. Template arguments cannot erase borrowed lifetimes.

In `consumer/owner/include/composition.hpp`, this codec moves a shared pointer
into and out of an application-defined `Handle<T>`.

```cpp
template <typename T>
struct HandleCodec {
  using Native = Handle<T>;
  using Repr = std::shared_ptr<T>;
  static Native lift(Repr ptr) noexcept { return {std::move(ptr)}; }
  static Repr lower(Native handle) noexcept { return std::move(handle.ptr); }
};
```

In `consumer/src/reuse.rs`, `Element` names `composition::Item` from another
crate. `Record` names `composition::Entry<composition::Item>`.

```rust,ignore
#[cxx_arg(name = "row", via = composition::HandleCodec<Record>)]
#[cxx_return(via = composition::HandleCodec<Element>)]
fn share_item(row: SharedPtr<Record>) -> Result<SharedPtr<Element>>;
```

A qualified argument is parsed as a codec path. For example, pass `Element`
for the native type above. Putting `composition::Item` there bypasses bridge
name resolution. Use `#[cxx_instance(...)]` to name a downstream specialization
in a signature. A codec used only in `via` needs no Rust declaration. Expansion
allows 16 template levels and 4096 nodes. For larger expressions, use a C++
codec alias in the header.

A composition can delegate to another codec. `open_codec::Wrap` keeps the
inner representation and wraps the native value in an `Envelope`.

```cpp
template <typename C>
struct Wrap {
  using Native = Envelope<typename C::Native>;
  using Repr = typename C::Repr;
  static Native lift(Repr value) { return {C::lift(std::move(value))}; }
  static Repr lower(Native item) { return C::lower(std::move(item.value)); }
};
```

`reverse_numbers` wraps the built-in codecs in both directions. In the same
bridge, `batch` uses `rust::codec::Vector<open_codec::Checked>` to convert
each `i32` to or from a move-only parcel.

```rust,ignore
#[cxx_arg(name = "numbers", via = open_codec::Wrap<
    rust::codec::Optional<rust::codec::Vector<rust::codec::Identity<i32>>>>)]
#[cxx_return(via = open_codec::Wrap<
    rust::codec::Optional<rust::codec::Vector<rust::codec::Identity<i32>>>>)]
fn reverse_numbers(numbers: Option<Vec<i32>>) -> Result<Option<Vec<i32>>>;
```

## Converting standard containers

The five built-in codecs live in `rust::codec` and require C++17 or later.
Using one directly in `via`, even nested, adds `"rust/cxx_codec.h"` to the
generated implementation. Include it in any header that names a built-in
codec or specializes `IsOwnedNative`. Other codecs can use their own headers.

| Codec | `Native` | `Repr` |
| --- | --- | --- |
| `Identity<T>` | `T` | `T` |
| `Optional<C>` | `std::optional<C::Native>` | `rust::Option<C::Repr>` |
| `Vector<C>` | `std::vector<C::Native>` | `rust::Vec<C::Repr>` |
| `UniqueValue<T>` | `T` | `std::unique_ptr<T>` |
| `OptionalOwned<T>` | `std::optional<T>` | `std::unique_ptr<T>` |

`Identity` and the `Repr` of a `Vector` element accept only `bool`, C++
`char`, bridge integers, `f32`, `f64` and `rust::String`. `Identity` keeps
`rust::String` unchanged. Define encoding and validation in your own codec
for `std::string` or arbitrary bytes. `Vector` handles `std::vector<bool>`
by value. `Optional` accepts these leaves, vectors of leaves and further
supported `Option` layers. In `consumer/src/container_codec.rs`,
`Option<Option<Vec<i32>>>` distinguishes `None`, `Some(None)` and
`Some(Some(vec![]))`.

## Choosing an optional representation

In `consumer/src/open_codec.rs`, `pack` takes and returns `std::optional<Parcel>`
in C++. Rust sends an element owner and receives an owner of the optional.

```rust,ignore
#[namespace = "open_codec::model"]
#[cxx_name = "Parcel"]
type Item;

#[cxx_arg(name = "item", via = rust::codec::OptionalOwned<Item>)]
#[cxx_return(via = rust::codec::UniqueValue<CxxOptional<Item>>)]
fn pack(item: UniquePtr<Item>) -> Result<UniquePtr<CxxOptional<Item>>>;
```

* `OptionalOwned<T>` maps a null owner to `std::nullopt` and back without
  allocating. A present input moves out of its owner. A present result moves
  into a new owner. `T` needs neither a copy nor a default constructor.
* `UniqueValue<std::optional<T>>` moves the entire optional. `lift` rejects
  a null input before the call. `lower` allocates a new owner even for an
  empty optional. Thus `pack` maps null to an owned empty optional, and
  `unpack` reverses the conversion.

`OptionalOwned<CxxOptional<Item>>` adds a second optional layer. A null pointer
means outer absence, a non-null empty optional means `Some(None)`, and an
engaged inner optional means `Some(Some(item))`. Choose the conversion
explicitly. Allocation failure raises `std::bad_alloc` and reaches Rust as
`Err`. It must never be reported as absence.

## Moving a nested native value

When the bridge supports ownership of the exact native type, move it as a
whole without requiring a Rust layout for each element.

```rust,ignore
#[cxx_return(via = rust::codec::UniqueValue<CxxVector<CxxOptional<Item>>>)]
fn make_rows(empty: bool) -> Result<UniquePtr<CxxVector<CxxOptional<Item>>>>;
```

End all borrows before moving a value. Exclude aliases, pins and invariants
that depend on its address. The adapters check native ownership, nonthrowing
move construction and destruction at every level of `std::vector` and
`std::optional`. The element `Repr` must also support nonthrowing moves and
destruction. In `consumer/include/demo/open_codec.hpp`, the opt-in for the
native leaf appears at global scope before the first instantiation.

```cpp
template <>
struct rust::codec::IsOwnedNative<open_codec::model::Parcel> : std::true_type {
};
```

Only specialize `IsOwnedNative` if the leaf owns its data, the moved-from
source can be destroyed safely and the destination stays valid afterwards.
Never opt in views, borrowed pointers or pinned objects. This promise cannot
extend the Rust ABI or generate `UniquePtr` operations. The bridge must
already support the exact representation. The following restrictions apply
to the built-in adapters, even when a type is available elsewhere in a bridge.

| Unsupported composition | Reason and alternative |
| --- | --- |
| `Identity<T>` for a custom native class | Native ownership cannot supply a Rust layout. Write a codec with a supported `Repr`. |
| `Optional<UniqueValue<T>>` or `Optional<OptionalOwned<T>>` | The adapter excludes `unique_ptr` as an element representation. Use `OptionalOwned<T>` for outer absence or own the whole nested optional. |
| `Vector<Optional<Identity<T>>>` or `Vector<Vector<Identity<T>>>` | `Vec<Option<T>>` and `Vec<Vec<T>>` lack the required element ABI. Borrow the native container or use `UniqueValue` for the whole value. |
| `Vector<UniqueValue<T>>` or `Vector<OptionalOwned<T>>` | `unique_ptr` is outside the supported `Vec` leaves. Transfer the entire native vector or convert to a supported leaf. |
| `Vector<C>` producing `Vec<Box<T>>` | Rust must be able to drop every moved-from slot. A nonthrowing move alone cannot guarantee this. Choose a supported leaf. |

## Keeping a view alive for one call

Append `, scoped` after `via` on each argument that needs temporary storage.
Only this flag selects `prepare` and `view`. Without it even a name ending in
`CxxScoped` selects `lift`. If `lift` is missing, check the flag first. It
cannot appear on receivers or `#[cxx_return]`.

In `consumer/include/demo/types.hpp`, the primary `ScopedOwner` template moves
only the pointer. Even an immovable object can stay at its original address.

```cpp
template <typename T>
struct ScopedOwner {
  using Repr = std::unique_ptr<T>;
  using Storage = Repr;
  using Native = const T &;
  static Storage prepare(Repr owner) {
    if (!owner) {
      throw std::invalid_argument("null scoped owner");
    }
    return owner;
  }
  static Native view(Storage &owner) noexcept { return *owner; }
};
```

`consumer/src/templates.rs` mixes three such arguments with an ordinary codec.
`ReadId` copies the returned reference's ID while its owner is still alive.

```rust,ignore
#[cxx_arg(name = value, via = demo::ScopedOwner<MoveOnly>, scoped)]
#[cxx_arg(name = key, via = demo::Positive<rust::codec::Identity<i32>>)]
#[cxx_arg(name = handle, via = demo::ScopedOwner<NodeHandle>, scoped)]
#[cxx_arg(name = node, via = demo::ScopedOwner<StableNode>, scoped)]
#[cxx_return(via = demo::ReadId<StableNode>)]
fn select_stable(
    value: UniquePtr<MoveOnly>,
    key: i32,
    handle: UniquePtr<NodeHandle>,
    node: UniquePtr<StableNode>,
) -> Result<i32>;
```

1. Take ownership of all transferred inputs, including unconverted arguments.
2. Run `lift` or `prepare` in parameter order, regardless of attribute order.
3. Construct views from the final `Storage` objects in parameter order. Keep
   them at stable addresses. Never borrow from a `prepare` parameter.
4. Invoke the target. Verify that it never retains, invalidates or captures
   the view for later use. CXX cannot infer this from a C++ declaration.
   Each reentrant call has its own storage.
5. Run `lower` if requested. The Rust result must be independent of the call.
   A scoped call cannot return a borrow, view, `CxxRef` or `CxxMut`, even
   through a shared struct, alias or container.
6. Destroy the views before the storage. On success or exception, each
   constructed local is destroyed once in reverse construction order.

Input takeover, final transfer and destruction must be nonthrowing. The default
handler converts `std::exception` to `Err`. Translate other exceptions in C++.
An input conversion failure skips the target. A target or `lower` failure can
leave side effects. Check those and obtain new inputs before retrying.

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
