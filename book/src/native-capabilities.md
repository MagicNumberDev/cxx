# Native access and C++ inheritance

A bridge can read a native object without knowing how to move, replace or
destroy it. Choose operations according to the guarantees your C++ code provides.

## Choosing the borrow source

Use a Rust borrow when C++ can honor Rust's aliasing rules. In
`consumer/src/text.rs`, `borrow16` ties a view to its string. The consumer's
`unicode20` feature enables the writable C++20 span example.

```rust,ignore
fn borrow16<'a>(s: &'a CxxBasicString<CxxChar16>) -> CxxU16StringView<'a>;
#[cfg(feature = "unicode20")]
fn update<'a>(v: CxxSpan<&'a mut [i32]>) -> Result<CxxSpan<&'a mut [i32]>>;
```

Tie a returned view to an input reference, slice, span or string view. With
multiple inputs, name the lifetime of the actual source. An elided method
result borrows from the receiver. Use `'static` for a read-only view only
when storage remains valid for the program's lifetime. A safe mutable span
return requires an exclusive input. Preserve exclusivity across every C++
copy of the span and every callback.

Use `CxxRef` or `CxxMut` when C++ permits aliases. A safe function taking a
native handle cannot return a Rust borrow or view, even inside a shared struct,
array, `Vec` or `Result`. Return a native handle tied to the input, or copy the
data into an owned result. See [Codecs and callbacks](extension-codecs.md).

## Reading and owning native storage

| Bridge type | Available operations |
| --- | --- |
| `&CxxOptional<T>` | `is_some`, `is_none` and `as_ref` inspect the original `std::optional<T>`, even for an immovable `T`. Enable `c++17` and compile as C++17 or later. |
| `&CxxVector<CxxOptional<T>>` | Use `len`, `capacity`, `is_empty`, `get` and `iter`. Call `as_ref` on a slot to borrow its value. |
| `UniquePtr<CxxOptional<T>>` | Distinguish a null owner, an empty optional and a live value. Moving the handle preserves the element address. Dropping the owner destroys the optional and any live element in place. |
| A smart pointer stored inside a native container | `is_null`, `as_ptr` and `as_ref` inspect a unique or shared pointer without acquiring ownership. A borrowed weak pointer only reports `expired()`, a snapshot. |

Keep the owner, enclosing storage and projected object alive and stable until
the last use of a Rust borrow. Exclude conflicting writes, reset, erasure,
replacement and reallocation through all aliases, including during callbacks.
Use an owned snapshot if storage may change before the borrow ends.

Passing `UniquePtr<CxxOptional<T>>` directly moves a handle. Applying
`UniqueValue<CxxOptional<T>>` moves the optional itself and requires a
non-null owner. `OptionalOwned<T>` moves the element and uses a null
`UniquePtr<T>` for absence. End all borrows before moving a value. For an
immovable or pinned element, keep its storage in place and borrow it. See
[Choosing an optional representation](extension-codecs.md#choosing-an-optional-representation).

## Writing and relocating elements

For `T: VectorElement`, a pinned mutable vector provides `index_mut`, `iter_mut`
and `reserve`. `push`, `pop` and slice access also require
`ExternType<Kind = Trivial>`. Reading a nested vector alone grants none of
these operations. `std::vector<bool>` cannot provide an addressable `bool`.

Request growth separately in the defining bridge, as in `consumer/src/mutation.rs`.

```rust,ignore
#[cxx_reserve]
impl CxxVector<CxxOptional<Ticket>> {}
```

On a pinned mutable vector, unsafe `try_reserve(additional)` checks
`len() + additional`. It requires C++ exceptions and nonthrowing move
construction of the vector element, here `std::optional<Ticket>`. Overflow or
a caught reserve exception returns `ReserveError` and leaves the vector
unchanged. Reallocation invalidates old element addresses. Exclude aliases
and reentry during relocation, including from allocators and destructors.
Pinning the vector alone cannot protect element addresses. Never relocate a
pinned element or one whose invariants depend on its address.

`CxxOptional<T>` has no general mutable projection, reset, take or replacement
API. Private helpers must enforce exclusive access for mutation and preserve
pinned elements at their addresses through in-place destruction. Audit each
operation separately. `Result` reports exceptions without providing rollback.
In `consumer/src/mutation.rs`, the owner rejects reentrant edits. C++ constructs
a candidate before a nonthrowing move, so construction failure preserves the
old slot. In `consumer/src/optional.rs`, a throwing `emplace` leaves it empty.

## Native permissions and independent projections

`CxxRef<'a, T>` carries C++ `const T&` access. `CxxMut<'a, T>` carries `T&`
access. `as_const()` drops write permission for that copy only. Both handles
can alias and are confined to the current thread. Neither grants a Rust
reference, exclusivity or ownership. Keep the target live and stable for `'a`.
The unsafe `cxx_ref` and `cxx_mut` projections on `UniquePtr` and `SharedPtr`
require checking all aliases and possible reentry. Declare C++ functions
accepting `CxxMut` to a built-in container or shared layout as `unsafe fn`.

Tie a native result to the receiver or a direct reference or handle input.
An elided free function needs a single source. For example, these declarations
in `consumer/src/references.rs` preserve the input's permission.

```rust,ignore
fn read(v: CxxRef<Inventory>) -> CxxRef<Inventory>;
fn checked<'a>(v: CxxMut<'a, Inventory>, fail: bool) -> Result<CxxMut<'a, Inventory>>;
```

For a writable result, each matching input must permit writes. A read-only
input or a nested borrow sharing the result lifetime blocks the conversion.
Use separate lifetimes only when the implementation guarantees that the
result comes from the writable source.

The exception is a const method projecting **independently writable storage**.
Receiver and target must be distinct opaque C++ types. Mark the method itself
`unsafe fn` inside `unsafe extern "C++"`. In `consumer/include/demo/references.hpp`,
`User` implements `Player` and owns a stable `mutable Storage` subobject.

```rust,ignore
#[cxx_name = "getInventory"]
unsafe fn inventory<'a>(self: &'a Player) -> CxxMut<'a, Inventory>;
```

At `unsafe { player.inventory() }`, verify that the distinct opaque target
stays alive, writable and at a stable address for the receiver borrow. Check
that every safe operation permits aliases, including two calls returning the
same object. This exception cannot upgrade the receiver itself or a read-only
free-function argument. If the contract fails, return `CxxRef` for reads or
require a writable receiver for mutation. See the
[bridge and call site](attributes.md#native-c-references).

## Borrowing across an inheritance hierarchy

The bridge has no automatic inheritance conversions. Declare each conversion
explicitly and preserve its lifetime and permissions, as in `consumer/src/mutation.rs`.

```rust,ignore
fn as_base<'a>(value: CxxRef<'a, Derived>) -> CxxRef<'a, Base>;
fn as_derived<'a>(value: CxxRef<'a, Base>) -> Result<CxxRef<'a, Derived>>;
```

In `consumer/src/mutation.cc`, `static_cast<const Base &>(value)` selects a
public, unambiguous base. Multiple inheritance can place that subobject at a
nonzero offset. Let C++ adjust the pointer. Never reinterpret it in Rust.
The reverse conversion uses `dynamic_cast<const Derived &>(value)` with a
polymorphic base, RTTI and exceptions enabled. A mismatched dynamic type throws
`std::bad_cast`, which reaches Rust as `Err`. The original borrow remains valid.

A borrowed conversion creates no new owner. Transfer ownership in C++ only
when the deleter destroys the complete object exactly once. In the example,
`std::unique_ptr<Base>` relies on `Base` having a public virtual destructor.
For shared ownership, preserve the original control block and keep the adjusted
subobject alive. Never construct an owner from a borrowed address.

## Naming and reusing compositions

Place `#[cxx_alias]` on the module after `#[cxx::bridge]`. In
`consumer/src/reuse.rs`, the bridge uses the full types in its signatures.
These attributes generate public Rust names for use outside the module.

```rust,ignore
#[cxx_alias(PairArrays = CxxList<CxxPair<i32, CxxArray<u16, 3>>>)]
#[cxx_alias(OwnedPairs = UniquePtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
#[cxx_alias(SharedPairs = SharedPtr<CxxList<CxxPair<i32, CxxArray<u16, 3>>>>)]
```

```rust,ignore
let read: fn(&ffi::Store) -> &ffi::PairArrays = ffi::imported_pair_array_list;
let call: fn(ffi::OwnedPairs) -> Result<ffi::SharedPairs, cxx::Exception> = ffi::share_pairs;
```

Choose a fresh name and a composition already used by this bridge, including
the exact array extent and pointer type. Aliases require types without
borrowed lifetimes. Keep lifetime-bearing types explicit in signatures.
The alias follows the original `cfg` and access mode. Naming a pointer used
only for borrowed access cannot grant ownership or generate new operations.

Give each specialization one provider. For a named leaf, import its checked
external type alias from the defining bridge. For a composition of standard
types, import the provider's operations inside the consuming bridge.

```rust,ignore
#[cxx_reuse(composition_owner::ffi)]
impl CxxVector<CxxOptional<i32>> {}
```

For `OwnedPairs` and `SharedPairs`, the importer applies `#[cxx_reuse]` to
both full pointer types. The provider in `consumer/owner/src/lib.rs` requests
both kinds of ownership. Reusing the underlying list alone grants neither.
If definitions collide, replace duplicate implementations with imports.
For missing operations, request them in the provider, match its `cfg` and
link its native library.
