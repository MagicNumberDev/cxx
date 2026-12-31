# CXX with a caller-built runtime

Use this entry **instead of** `cxx` when your build must compile the CXX
runtime with the same toolchain as your native code. Pin `cxx-external` and
`cxx-build` to the same fork revision. Keep the dependency name `cxx` for
`#[cxx::bridge]` and the paths it generates:

```toml
[dependencies]
cxx = { package = "cxx-external", git = "https://github.com/MagicNumberDev/cxx", rev = "f32ffcbe0af3d0ba5f6ac96440520d1056db2b11", features = ["c++17"] }

[build-dependencies]
cxx-build = { git = "https://github.com/MagicNumberDev/cxx", rev = "f32ffcbe0af3d0ba5f6ac96440520d1056db2b11", subdirectory = "bridge/build" }
```

The `rev` above is the first commit that contains this package. Both entries
may omit `rev` and use `branch = "cxx-external-entry"` instead to follow the
branch. `cxx-build` lives at the repository root's `bridge/build`, not inside
`cxx-external`, which is why it needs `subdirectory`.

## Symlinks

`cxx-external/src` and `cxx-external/include` are Git symlinks to `../src` and
`../include`, so this entry shares the ordinary entry's Rust implementation,
`src/cxx.cc` and headers. Linux and macOS check symlinks out by default.

On Windows the checkout needs `core.symlinks=true`, which requires Developer
Mode or an administrator prompt. Without it `src` is checked out as a plain
file containing the link target, and the build fails. Enable it before
checking out:

```console
$ git config core.symlinks true
```

In the **direct dependent**'s build script, take `DEP_CXXBRIDGE1_RUNTIME_SOURCE`
from `std::env::var_os` and add that file once to the target containing the
bridge and handwritten sources. For example, pass it to `cc::Build::file` on
the builder returned by `cxx_build::bridges`, or to CMake's `target_sources`.
Track changes to the source and headers with `cargo:rerun-if-changed`.
`DEP_CXXBRIDGE1_HEADER`, `DEP_CXXBRIDGE1_HEADER_CODEC` and
`DEP_CXXBRIDGE1_HEADER_FUNCTION` are the same inputs used by `cxx-build`.

The caller selects the compiler, C++ standard matching the Rust features,
standard library, CRT and other ABI settings, and arranges final linkage.
This entry neither compiles a runtime nor links `link-cplusplus`. With Clang,
`cpp_set_stdlib` selects both headers and link library; `cpp_link_stdlib` only
sets the latter. For CMake static archives, propagate the required standard
library to the final linker as well.

Both entries use `links = "cxxbridge1"`, so Cargo rejects a graph containing
both. This does **not** count external runtime providers. Every final binary,
library or test that uses runtime symbols must link exactly one compatible
provider. Test through a consuming package that supplies it; the external
entry alone is not a standalone provider. Use the ordinary entry otherwise.
