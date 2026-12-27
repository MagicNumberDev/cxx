# Extension consumer

An independent crate that builds against this fork's `cxx` and `cxx-build` the
way a downstream crate would. It is not a member of the workspace.

| Path | What it shows |
| --- | --- |
| `src/references.rs` | Native handles, multiple inheritance, virtual dispatch, aliasing shared pointers and exceptions. |
| `src/native_events.rs`, `src/native_events.cc` | Scoped Rust closures and synchronous reentry through three native callback signatures. |
| `src/manual.rs` | The handwritten bridge: a `using` in the header for the template instance, `unique_ptr` in place of by-value handles, and a `Box<Transform>` callback. This is the behavioral reference. |
| `src/templates.rs` | Named instances of templates (`#[cxx_template]`, `#[cxx_instance(Handle<Node>)]`), a native return and argument converted by a codec (`#[cxx_return]`, `#[cxx_arg]`), an owning callback argument (`#[cxx_arg]` without `native`), and a C++-created function wrapper called explicitly from Rust. The header needs no `using` for the instance; the generated code spells it as the template does. |
| `src/optional.rs` | Borrowed strings and immovable elements, owned optionals, restricted mutation and a fixed-size vector of optionals. |
| `src/composition.rs` | Both nesting orders, repeated constructors, pointer projections, weak expiration, null states and shared ownership. |
| `owner/`, `src/reuse.rs` | Two crates use different Rust names for one native specialization and share operations for standard types. |
| `src/mutation.rs`, `src/mutation.cc` | Explicit growth of a move-only vector, failed construction, replacement, reentry and resource counts. |
| `src/window.rs`, `include/demo/window.hpp` | A downstream container used as both a parent and a child, with an immovable leaf. |
| `src/events.rs`, `include/demo/events.hpp` | Borrow two binary views during a reentrant callback. Only a copied snapshot survives delivery. |
| `include/demo/types.hpp`, `src/demo.cc` | Native types, factories and implementations. |
| `src/arc.rs`, `include/demo/arc.hpp` | Strong and weak counts, moves, upgrades and exception cleanup. |
| `src/sequences.rs`, `include/demo/sequences.hpp` | Borrowed deques and linked lists in both directions, including nested sequences. |
| `src/outcome.rs` | Rust `Result<T, E>` values and a separate outer `Result` for exceptions. |
| `src/mixed.rs` | Reentry and cleanup of a C++ deque of variants or a Rust `Box` across a throwing call. |
| `expected/generated.rs` | Separate C++23 example for borrowing the value or error of `std::expected`. |
| `optional-ref/` | Standalone C++26 reference specialization probe, separate from the C++17 build. |

`templates.rs` also contains the O2a sample: `#[cxx_instance(optional<StableNode>)] type Opt` borrows a `std::optional` owned by `OptionalStore` through a named template instance. `StableNode` deletes copy and move; reads compare the container and element addresses, check that no construction or copy happened, and pass the same container back to C++. `get_node` is the safe projection over the private pointer helper; its lifetime is tied to the borrow of the optional, and resetting the store while a projection is alive is rejected by the borrow checker (`tests/ui/optional_*`). The O1 codec paths remain the by-value comparison.

The manual and template bridges exercise self-unregistration. Each slot copies the callable under a mutex and invokes it after unlocking. Replacing a slot swaps the previous callable out for destruction after unlocking, so captures may reenter from `Drop`.

The manual and template bridges share one implementation. A bridge defines an entry point for every function it declares, named after the function's Rust name, so the second bridge has its own C++ functions (`instance_handle_*`), which forward to the first set. The owning callback is a function template in the header: a header listed in `include!` is included before the bridge declares its types, so `Transform` and its `call` can only be looked up where the template is instantiated.

Run it from the repository root:

```sh
cargo run --locked --manifest-path consumer/Cargo.toml --target-dir target/consumer
```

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
`rust/cxx.h` together. Regenerate all bridge headers and implementations,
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
