# Extension consumer

An independent crate that builds against this fork's `cxx` and `cxx-build` the
way a downstream crate would. It is not a member of the workspace.

| Path | What it shows |
| --- | --- |
| `src/manual.rs` | The handwritten bridge: a `using` in the header for the template instance, `unique_ptr` in place of by-value handles, and a `Box<Transform>` callback. This is the behavioral reference. |
| `src/templates.rs` | Named instances of templates (`#[cxx_template]`, `#[cxx_instance(Handle<Node>)]`), a native return and argument converted by a codec (`#[cxx_return]`, `#[cxx_arg]`), an owning callback argument (`#[cxx_arg]` without `native`), and a C++-created function wrapper called explicitly from Rust. The header needs no `using` for the instance; the generated code spells it as the template does. |
| `include/demo/types.hpp`, `src/demo.cc` | The C++ side, shared by both bridges. |

Both bridges exercise self-unregistration: each slot copies the callable under a mutex and invokes it after unlocking. Replacing a slot swaps the previous callable out for destruction after unlocking, so captures may reenter from `Drop`.

Both bridges end up in the same implementation. A bridge defines an entry point for every function it declares, named after the function's Rust name, so the second bridge has its own C++ functions (`instance_handle_*`), which forward to the first set. The owning callback is a function template in the header: a header listed in `include!` is included before the bridge declares its types, so `Transform` and its `call` can only be looked up where the template is instantiated.

Run it from the repository root:

```sh
cargo run --locked --manifest-path consumer/Cargo.toml --target-dir target/consumer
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
