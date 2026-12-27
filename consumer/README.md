# Extension consumer

An independent crate that builds against this fork's `cxx` and `cxx-build` the
way a downstream crate would. It is not a member of the workspace.

Run the C++17 examples from the repository root. [main.rs](src/main.rs) runs
the assertions and prints `ok` on success. Enable exceptions and RTTI for the
consumer, including `/EHsc` on MSVC.

```sh
cargo run --locked --manifest-path consumer/Cargo.toml --target-dir target/consumer
```

[Native access and C++ inheritance](../book/src/native-capabilities.md) covers
borrow sources, `unsafe fn inventory` and operation reuse. See
[Attributes](../book/src/attributes.md#cxx_return) for bridge declarations and
[Codecs and callbacks](../book/src/extension-codecs.md) for the five built-in
codecs, supported combinations and callback lifetimes.

`cxx-build` exposes the optional headers alongside `rust/cxx.h`. Include
`"rust/cxx_codec.h"` for [standard container codecs](include/demo/container_codec.hpp)
or `"rust/cxx_function.h"` for [callback helpers](include/demo/native_events.hpp).
For a manual build, install [cxx_codec.h](../include/cxx_codec.h) and
[cxx_function.h](../include/cxx_function.h) as needed under the same `rust/`
include directory. `cxxbridge --header` emits only `rust/cxx.h`. If an include
fails, check the include root and use headers from the same revision.

| Path | What it shows |
| --- | --- |
| [src/references.rs](src/references.rs) | An independent writable projection from a const method, virtual dispatch and aliasing shared pointers. |
| [src/open_codec.rs](src/open_codec.rs), [open_codec.hpp](include/demo/open_codec.hpp), [open_codec.cc](src/open_codec.cc) | User codecs, recursive `via`, optional ownership, allocation failure and cleanup. |
| [src/container_codec.rs](src/container_codec.rs) | By-value `Vec<bool>`, optional vectors, `UniqueValue` and cleanup after conversion failures. |
| [src/native_events.rs](src/native_events.rs), [src/native_events.cc](src/native_events.cc) | Borrowed and retained Rust closures and explicit copying of native functions. |
| [src/manual.rs](src/manual.rs) | A handwritten template alias, `unique_ptr` handles and a `Box<Transform>` callback. |
| [src/templates.rs](src/templates.rs) | Named template instances, argument and return codecs, scoped views and an owning callback. |
| `src/optional.rs` | Borrowed strings and immovable elements, owned optionals, restricted mutation and a fixed-size vector of optionals. |
| `src/composition.rs` | Both nesting orders, repeated constructors, pointer projections, weak expiration, null states and shared ownership. |
| `owner/`, `src/reuse.rs` | Two crates use different Rust names for one native specialization and share operations for standard types. |
| [src/mutation.rs](src/mutation.rs), [src/mutation.cc](src/mutation.cc) | Vector growth, replacement, reentry, checked casts across multiple inheritance and virtual destruction. |
| `src/window.rs`, `include/demo/window.hpp` | A downstream container used as both a parent and a child, with an immovable leaf. |
| `src/events.rs`, `include/demo/events.hpp` | Borrow two binary views during a reentrant callback. Only a copied snapshot survives delivery. |
| `include/demo/types.hpp`, `src/demo.cc` | Native types, factories and implementations. |
| `src/arc.rs`, `include/demo/arc.hpp` | Strong and weak counts, moves, upgrades and exception cleanup. |
| `src/sequences.rs`, `include/demo/sequences.hpp` | Borrowed deques and linked lists in both directions, including nested sequences. |
| `src/outcome.rs` | Rust `Result<T, E>` values and a separate outer `Result` for exceptions. |
| `src/mixed.rs` | Reentry and cleanup of a C++ deque of variants or a Rust `Box` across a throwing call. |
| `expected/generated.rs` | Separate C++23 example for borrowing the value or error of `std::expected`. |
| `optional-ref/` | Standalone C++26 reference specialization probe, separate from the C++17 build. |

## Following the examples

[The templates bridge](src/templates.rs) names `std::optional<StableNode>`
with `#[cxx_instance(optional<StableNode>)]`. `get_node` borrows the original
immovable element from `OptionalStore`. Reset requires exclusive access after
the borrow ends. The by-value examples use a codec instead.

Start with `open_codec::exercise()` in [main.rs](src/main.rs). The
[bridge](src/open_codec.rs) uses `Item` for `open_codec::model::Parcel`.
`pack` takes a nullable element owner and returns an owner of the optional.

```rust,ignore
#[cxx_arg(name = "item", via = rust::codec::OptionalOwned<Item>)]
#[cxx_return(via = rust::codec::UniqueValue<CxxOptional<Item>>)]
fn pack(item: UniquePtr<Item>) -> Result<UniquePtr<CxxOptional<Item>>>;
```

`pack(UniquePtr::null())` produces an owned empty optional. Passing null to
`unpack` fails before the call. `nested` distinguishes outer absence from a
present empty optional. `exercise_owned` checks that absence allocates nothing
and a failed allocation returns `Err`. Obtain a new input before retrying.

In [open_codec.hpp](include/demo/open_codec.hpp), `Checked` works alone and
inside `Vector`. `Wrap` delegates to built-in codecs. `flags` uses only
`Decode<u16>` for input and `Encode<u8>` for output through both `Optional`
and `Vector`. `Share` transfers shared handles to an immovable key or a
string. In
[reuse.rs](src/reuse.rs), `share_item` uses [HandleCodec](owner/include/composition.hpp)
with two types imported from the provider crate. Qualify nested codec paths
and use local bridge names for native arguments.

For a borrowed conversion, follow `exercise_scoped_codecs` in [main.rs](src/main.rs)
through `scoped_pair` to [the C++ implementation](src/demo.cc). Add `scoped`
after `via` for each argument that needs temporary storage. Even a codec named
`CxxScoped` uses `lift` without the flag. The example checks cleanup after
failures in `prepare`, `view`, the target and `lower`. `exercise_scoped_threads`
runs independent calls on several threads, including nested calls. In
[templates.rs](src/templates.rs), `select_stable` mixes `ScopedOwner<T>` with
an ordinary argument codec. `ReadId` copies the ID while the owner is live.
The target must never retain a view or use it asynchronously.

For a nested value, follow `exercise_nested` in [container_codec.rs](src/container_codec.rs)
to `NestedValue` in [container_codec.hpp](include/demo/container_codec.hpp).
`UniqueValue` moves the entire native vector through a `UniquePtr` and
preserves absent, empty and populated rows. A null owner fails before the
call. Use `make_nested(true)` for an empty vector.

The manual and template bridges use separate entry points for the same C++
implementation. Their slots copy the callable under a mutex, then invoke it
and destroy displaced targets outside the lock. In the native event examples,
`exercise_borrowed` checks same-thread reentry, expired copies and wrong-thread
calls. `exercise_retained` cancels a worker's copy independently of the original.
`exercise_worker_drop` checks final release on the worker after both success
and failure. `exercise_native` checks moves, throwing copies and shared captures.

## Reading sequences and returning handles

Use `for_each` for a single O(n) pass in either direction. The small indexed
checks in the sequence examples compare addresses and test bounds. Avoid an
index loop over `CxxList` or Rust `LinkedList`. Each `get(i)` starts at the
front and costs O(i), using `iter().nth(i)` on the Rust side. A full indexed
traversal costs O(n²). Both deque types support O(1) indexing.

`cpp_roundtrip_arc` returns the destination of the move. Returning the
moved-from `rust::Arc` source would make Rust's `into_arc` panic.
`cpp_moved_weak` deliberately returns a moved-from `rust::Weak`. Rust's
`into_weak` returns `Weak::new()` and `upgrade()` yields `None` even while the
original strong owner is alive.

## C++23 expected example

The default C++17 consumer uses Rust `Result<T, E>` for business outcomes.
The separate `expected23` example requires C++23 and a standard library with
`__cpp_lib_expected >= 202202L`. Run it from the repository root.

```sh
cargo run --locked --manifest-path consumer/Cargo.toml --features expected23 --example expected23
```

`expected/generated.rs` compares the address returned by `as_ref()` with the
active C++ object's address, even when both branches have the same type.
Keep that object alive and the branch unchanged until the borrow ends. The
bridge requires two addressable object types. C++ `std::expected<void, E>`
has no value object on success, so `CxxExpected<(), E>` is unsupported.

Using `CxxExpected` in a C++17 bridge triggers the diagnostic
`CxxExpected requires C++23 and __cpp_lib_expected >= 202202L`.

## Ownership and invalidation

The C++17 consumer enables the `c++17` feature of `cxx`. The templates bridge
owns the element and destruction implementations for `OptionalNode`. The
optional bridge reuses them through an alias. `own_node` distinguishes null,
empty, populated and failed construction. `as_pin_mut` is private to the
sample. The factory retains no aliases, the element cannot move, and reset,
replacement and deletion destroy it in place after exclusive access resumes.
Only the scalar example offers take, replace and swap. `NodeBatch` allocates
all slots before constructing elements and never grows after publication.

The isolated reference example can be run on Linux with a supporting libc++.
It checks the feature macro and instantiates the real reference specialization.

```sh
clang++ -std=c++26 -stdlib=libc++ -shared -fPIC consumer/optional-ref/ref.cc -o target/liboptref.so
rustc --edition 2024 consumer/optional-ref/main.rs -L native=target -l dylib=optref -o target/optref-test
LD_LIBRARY_PATH=target target/optref-test
```

With a compiler and standard library supporting `__cpp_lib_optional >= 202506L`,
run the generated bridge separately from the handwritten probe above.

```sh
cargo run --locked --manifest-path consumer/Cargo.toml --features optional-ref26 --example optional-ref26
```

`optional-ref/generated.rs` exercises both directions, including a throwing
call. In `optional-ref/generated.hpp`, `rebind` saves a const copy of `v`
then assigns `v = other`. That assignment changes the binding of `v`.
`++*copy` still updates the original target when the copy is engaged.
The bridge passes nullable pointers and C++ constructs and inspects native
optional references. This makes no assumption about the standard library ABI.

## Pinning a revision

The checkout here uses path dependencies so it builds against the working
tree. A downstream crate pins the fork's `cxx` and `cxx-build` to the same Git
URL and full revision, and builds the CLI from that revision as well:

```toml
[dependencies]
cxx = { git = "https://example.invalid/MagicNumberDev/cxx", rev = "<full-sha>" }

[build-dependencies]
cxx-build = { git = "https://example.invalid/MagicNumberDev/cxx", rev = "<full-sha>" }
```

If several crates in the dependency graph depend on `cxx`, align them at the
workspace root with `[patch.crates-io]`. A patch inside a dependency library
does not propagate upward. `cargo tree -d`
and `cargo tree -i cxx` show duplicate or conflicting sources, and the
`links = "cxxbridge1"` key makes Cargo reject two different crates providing
the runtime.

On upgrade, update the macro, runtime, build helper, generator, CLI and
`rust/cxx.h` together with any optional headers you use. Regenerate all bridges,
then rebuild the Rust and C++ artifacts from scratch, including any cached
native libraries containing bridge code.

The fork preserves the bridge ABI of existing upstream declarations on the
same upstream baseline and target configuration. Fork extensions can change
their protocol independently. Generated C++ using extensions rejects a
missing or incompatible `CXXBRIDGE1_EXTENSIONS_VERSION` in `rust/cxx.h`.
This checks the header only. Matching protocol numbers do not guarantee that
artifacts from different Git revisions work together. A host or plugin's
public ABI remains a separate downstream contract.

## Sharing native operations

[The provider](owner/src/lib.rs) and [the importer](src/reuse.rs) both use
`#[cxx_alias(PairArrays = CxxList<CxxPair<i32, CxxArray<u16, 3>>>)]` on the
bridge module. `read_pairs` uses `ffi::PairArrays` in Rust while the bridge
signature spells out the composition. The alias adds no operations.
`exercise_owned_pairs` passes `OwnedPairs` to `share_pairs` and checks that
`SharedPairs` preserves the object address until the last owner drops.

`owner/` builds its own Rust and C++ library. `src/reuse.rs` consumes the
library's `Entry<Item>` under different Rust names and checks the addresses
of its nested vectors. Define operations in the bridge that owns the named
leaf, using an explicit `impl CxxVector<CxxOptional<Row>> {}` there if no
function in that bridge requests it. Other bridges use checked type aliases.

A composition of standard types has no local leaf. Pick one defining bridge
and import its operations wherever the same specialization is used again.

```rust,ignore
#[cxx_reuse(composition_owner::ffi)]
impl CxxVector<CxxOptional<i32>> {}
```

This imports the implementation markers for the nested expression and its
dependencies. The importing bridge emits no duplicate native definitions.
Place `cfg` on the bridge when switching providers. Independent builds cannot
automatically discover a second provider in an unrelated translation unit.
Use one provider throughout the linked program.

The same rule applies to `CxxVector<SharedPtr<i32>>`. The provider supplies
both vector access and the read-only pointer projection. The importer can
compare the vector address and borrow the pointee without cloning the handle.

## Adding a downstream container

`Window<T>` stores two elements and selects one. Declare the template, name
the closed instances `Page` and `Book`, and bind `selected` for each distinct
signature. Both bindings call the same C++ function template. The sample
borrows a `Cell` through two windows, two vectors and two optionals. It checks
the address against a direct C++ lookup. The only requested owner is the
outer `unique_ptr`.

All changes needed for this container are in the consumer header, bridge,
build inputs and test entry point. Its concrete instances use the existing
template identity and borrow rules. New native operations still need their
own safety contracts. For `#[cxx_reserve]`, the bridge requires C++ exceptions
and checks `std::is_nothrow_move_constructible<T>::value` for the vector
element `T`. Exclude aliases and reentry throughout reallocation. No pin or
other invariant may require an element to stay at its old address.

`src/text.rs` exercises the native strings and views under C++17. Use
`cargo run --locked --manifest-path consumer/Cargo.toml --features unicode20`
from the repository root to include C++20 `char8_t` and `std::u8string`.
