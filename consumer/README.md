# Extension consumer

An independent crate that builds against this fork's `cxx` and `cxx-build` the
way a downstream crate would. It is not a member of the workspace.

| Path | What it shows |
| --- | --- |
| `src/manual.rs` | The handwritten bridge: a `using` in the header for the template instance, `unique_ptr` in place of by-value handles, and a `Box<Transform>` callback. This is the behavioral reference. |
| `src/templates.rs` | Named instances of templates (`#[cxx_template]`, `#[cxx_instance(Handle<Node>)]`), a native return and argument converted by a codec (`#[cxx_return]`, `#[cxx_arg]`), an owning callback argument (`#[cxx_arg]` without `native`), and a C++-created function wrapper called explicitly from Rust. The header needs no `using` for the instance; the generated code spells it as the template does. |
| `src/optional.rs` | Borrowed strings and immovable elements, owned optionals, restricted mutation and a fixed-size vector of optionals. |
| `src/events.rs`, `include/demo/events.hpp` | Borrow two binary views during a reentrant callback. Only a copied snapshot survives delivery. |
| `include/demo/types.hpp`, `src/demo.cc` | Native types, factories and implementations. |
| `optional-ref/` | Standalone C++26 reference specialization probe, separate from the C++17 build. |

`templates.rs` also contains the O2a sample: `#[cxx_instance(optional<StableNode>)] type Opt` borrows a `std::optional` owned by `OptionalStore` through a named template instance. `StableNode` deletes copy and move; reads compare the container and element addresses, check that no construction or copy happened, and pass the same container back to C++. `get_node` is the safe projection over the private pointer helper; its lifetime is tied to the borrow of the optional, and resetting the store while a projection is alive is rejected by the borrow checker (`tests/ui/optional_*`). The O1 codec paths remain the by-value comparison.

The manual and template bridges exercise self-unregistration. Each slot copies the callable under a mutex and invokes it after unlocking. Replacing a slot swaps the previous callable out for destruction after unlocking, so captures may reenter from `Drop`.

The manual and template bridges share one implementation. A bridge defines an entry point for every function it declares, named after the function's Rust name, so the second bridge has its own C++ functions (`instance_handle_*`), which forward to the first set. The owning callback is a function template in the header: a header listed in `include!` is included before the bridge declares its types, so `Transform` and its `call` can only be looked up where the template is instantiated.

Run it from the repository root:

```sh
cargo run --locked --manifest-path consumer/Cargo.toml --target-dir target/consumer
```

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
workspace root with `[patch.crates-io]` rather than renaming the package; a
patch inside a dependency library does not propagate upward. `cargo tree -d`
and `cargo tree -i cxx` show duplicate or conflicting sources, and the
`links = "cxxbridge1"` key makes Cargo reject two different crates providing
the runtime. Extension-generated C++ automatically includes `rust/cxx.h` and
checks `CXXBRIDGE1_EXTENSIONS_VERSION`, so a mismatched header fails to compile rather
than linking against the wrong symbols.
