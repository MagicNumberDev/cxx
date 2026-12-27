# Offline ABI regression

From the repository root, run

```sh
python tests/abi/abi_diff.py
```

Use Python 3.10 or newer, Git, tar with symlink support, `clang++`, `llvm-nm`,
and an installed Rust toolchain (1.88 or newer). On Windows, enable symlinks
for the checkout and archive extraction. Use a Clang driver with GNU-style
flags for the standalone C++ checks. Set `$env:CXXFLAGS = "/EHsc"` in
PowerShell for Cargo builds targeting MSVC.

The check uses local objects for upstream 1.0.206
(`2e8802e36179eba8bf94f140b72a679636eb4d03`) and Optional v1
(`fc3f172eeb4078a92cad140c7391fb5aa91c97d8`). A CI checkout with
`fetch-depth: 0` supplies both on this branch. For a shallow checkout or a
source export, point `--history-repo` at a local clone containing both commits.
The history HEAD identifies the object store. Record the source revision and
any local edits separately.

For example, from the root of a full clone with a separate source export:

```sh
python tests/abi/abi_diff.py --repo /path/to/export --history-repo . --workdir target/abi/runs --target-dir target/abi/cli
```

`--repo` defaults to the tree containing the script. Relative work and target
paths resolve under that source tree. Each run creates a fresh subdirectory
under `--workdir` and prints its path. Capture stdout and stderr for the run log.
Use separate `--target-dir` paths for concurrent CLI builds. The default
locations are `target/close-abi/abi-diff` and `target/close-abi` respectively.

## Dependencies and results

Provide a populated Cargo cache with registry metadata and crates for both
workspaces and the Rust probes. The script runs Cargo offline. If a root
`Cargo.lock` exists, the current CLI build uses it with `--locked`. Otherwise
the script mirrors the workspace inputs into the run directory and generates
a private lockfile there. The extracted baseline and both probes also prepare
their locks privately. All builds and runs use `--offline --locked`.
Resolution can vary with the local cache and toolchain. Keep the printed
lockfile hashes and the run directory with the test record.

Success ends with `ABI differential checks passed.` The checks compare old
bridge bytes and symbol kinds, verify C++11 and C++17 runtime symbols, run
an old driver with the mixed bridge, and exercise Rust/C++ calls in both
version directions. Optional clients test `has_value` separately from the
six read and ownership operations. Matching versions must run and each
mismatched link must report the exact expected set of missing symbols.
