#!/usr/bin/env python3
"""Reproducible ABI differential regression for the upstream cxx 1.0.206 baseline.

The script reads the baseline from a local git object, builds the baseline and
current cxxbridge CLIs offline under target/close-abi, and runs the checks with
explicit tool paths. It never fetches from the network and removes proxy
variables from child environments.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

DEFAULT_BASELINE = "2e8802e3"
DEFAULT_OPTIONAL_V1_REV = "f5670e44"
DEFAULT_WORKDIR = Path("target/close-abi/abi-diff")
DEFAULT_TARGET_DIR = Path("target/close-abi")


def exe_name(stem: str) -> str:
    return f"{stem}.exe" if os.name == "nt" else stem


def display_cmd(cmd: list[object]) -> str:
    args = [str(arg) for arg in cmd]
    return subprocess.list2cmdline(args) if os.name == "nt" else shlex.join(args)


def offline_env() -> dict[str, str]:
    env = os.environ.copy()
    for key in list(env):
        lower = key.lower()
        if lower in {
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "no_proxy",
            "ftp_proxy",
            "socks_proxy",
        } or lower.endswith("_proxy"):
            env.pop(key, None)
    env["CARGO_NET_OFFLINE"] = "true"
    return env


def run(
    cmd: list[object],
    *,
    env: dict[str, str],
    cwd: Path | None = None,
    check: bool = True,
    echo: bool = False,
) -> subprocess.CompletedProcess[str]:
    print("+ " + display_cmd(cmd), flush=True)
    proc = subprocess.run(
        [str(arg) for arg in cmd],
        cwd=str(cwd) if cwd is not None else None,
        env=env,
        text=True,
        encoding="utf-8",
        errors="replace",
        capture_output=True,
    )
    if echo:
        if proc.stdout:
            sys.stdout.write(proc.stdout)
            sys.stdout.flush()
        if proc.stderr:
            sys.stderr.write(proc.stderr)
            sys.stderr.flush()
    if check and proc.returncode != 0:
        if not echo:
            if proc.stdout:
                sys.stdout.write(proc.stdout)
            if proc.stderr:
                sys.stderr.write(proc.stderr)
        raise RuntimeError(
            f"command exited with status {proc.returncode}: {display_cmd(cmd)}"
        )
    return proc


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def copy_fixture(repo: Path, name: str, destination: Path) -> None:
    source = repo / "tests" / "abi" / name
    if not source.is_file():
        raise RuntimeError(f"missing fixture: {source}")
    shutil.copyfile(source, destination)


def write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8", newline="\n") as stream:
        stream.write(text)


def extract_archive(repo: Path, rev: str, archive: Path, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    run(
        ["git", "-C", str(repo), "archive", "--format=tar", "-o", str(archive), rev],
        env=offline_env(),
    )
    tar = shutil.which("tar")
    if tar:
        run([tar, "-xf", str(archive), "-C", str(destination)], env=offline_env())
    else:
        import tarfile

        with tarfile.open(archive) as bundle:
            bundle.extractall(destination, filter="tar")


def resolve_tool(value: str, label: str) -> str:
    candidate = Path(value)
    if candidate.is_file():
        return str(candidate.resolve())
    found = shutil.which(value)
    if not found:
        raise RuntimeError(f"{label} not found: {value}")
    return found


def nm_symbol_map(obj: Path, nm: str, env: dict[str, str]) -> dict[str, str]:
    proc = run([nm, "--extern-only", "--format=posix", str(obj)], env=env)
    mapping: dict[str, str] = {}
    for line in proc.stdout.splitlines():
        parts = line.split()
        if len(parts) < 2:
            continue
        name, kind = parts[0], parts[1]
        if "cxxbridge1$" not in name or name.startswith("_Z") or "?" in name:
            continue
        mapping[name] = kind
    return mapping


def defined_symbols(mapping: dict[str, str]) -> set[str]:
    return {name for name, kind in mapping.items() if kind.upper() != "U"}


def compile_cpp(
    clang: str,
    source: Path,
    output: Path,
    std: str,
    includes: list[Path],
    env: dict[str, str],
    extra: list[str] | None = None,
) -> None:
    cmd: list[object] = [
        clang,
        f"-std=c++{std}",
        *[f"-I{include}" for include in includes],
        "-Wall",
        "-Wextra",
        "-Werror",
        "-fno-exceptions",
    ]
    if extra:
        cmd.extend(extra)
    cmd.extend(["-c", str(source), "-o", str(output)])
    run(cmd, env=env)


def compile_runtime(
    clang: str, source: Path, output: Path, std: str, env: dict[str, str]
) -> None:
    run(
        [
            clang,
            f"-std=c++{std}",
            "-fno-exceptions",
            "-ffunction-sections",
            "-fdata-sections",
            "-c",
            str(source),
            "-o",
            str(output),
        ],
        env=env,
    )


def extract_optional_macro(source: str, label: str) -> str:
    marker = "#define STD_OPTIONAL_OPS"
    start = source.find(marker)
    if start < 0:
        raise RuntimeError(f"{label}: STD_OPTIONAL_OPS macro not found")
    end = source.find('extern "C" {', start)
    if end < 0:
        raise RuntimeError(f"{label}: end of STD_OPTIONAL_OPS macro not found")
    return source[start:end]


def optional_ops_object(
    clang: str,
    nm: str,
    workdir: Path,
    label: str,
    macro: str,
    env: dict[str, str],
) -> tuple[Path, set[str]]:
    directory = workdir / "optional" / label
    directory.mkdir(parents=True, exist_ok=True)
    source = directory / "ops.cc"
    write_text(
        source,
        "#include <cstdint>\n"
        "#include <memory>\n"
        "#include <optional>\n"
        + macro
        + 'extern "C" { STD_OPTIONAL_OPS(i32, std::int32_t) }\n',
    )
    obj = directory / "ops.obj"
    run(
        [
            clang,
            "-std=c++17",
            "-fno-exceptions",
            "-c",
            str(source),
            "-o",
            str(obj),
        ],
        env=env,
    )
    symbols = defined_symbols(nm_symbol_map(obj, nm, env))
    if len(symbols) != 7:
        raise RuntimeError(
            f"{label}: expected 7 optional operation symbols, got {len(symbols)}: "
            + ", ".join(sorted(symbols))
        )
    return obj, symbols


def run_optional_probe(
    clang: str,
    workdir: Path,
    label: str,
    ops_obj: Path,
    client_version: str,
    should_link: bool,
    env: dict[str, str],
) -> None:
    directory = workdir / "optional" / f"probe-{label}-{client_version}"
    directory.mkdir(parents=True, exist_ok=True)
    version = "" if client_version == "v1" else "ext$2$"
    symbol = f"cxxbridge1${version}std$optional$i32$has_value"
    source = directory / "link.cc"
    write_text(
        source,
        "#include <cstdint>\n"
        "#include <optional>\n"
        f'extern "C" bool {symbol}(std::optional<std::int32_t> const&) noexcept;\n'
        "int main() {\n"
        "  std::optional<std::int32_t> value(42);\n"
        f"  return !{symbol}(value);\n"
        "}\n",
    )
    client_obj = directory / "link.obj"
    run(
        [
            clang,
            "-std=c++17",
            "-c",
            str(source),
            "-o",
            str(client_obj),
        ],
        env=env,
    )
    exe = directory / exe_name("link")
    link = run(
        [
            clang,
            "-std=c++17",
            str(client_obj),
            str(ops_obj),
            "-o",
            str(exe),
        ],
        env=env,
        check=False,
    )
    if should_link:
        if link.returncode != 0:
            raise RuntimeError(
                f"optional {label} client + {client_version} ops failed to link: "
                + link.stderr[:1000]
            )
        run([str(exe)], env=env)
        print(f"optional {client_version} client + {label} ops: link and run OK")
    else:
        if link.returncode == 0:
            raise RuntimeError(
                f"optional {label} client + {client_version} ops unexpectedly linked"
            )
        unresolved: set[str] = set()
        for line in link.stderr.splitlines():
            if "undefined" in line.lower():
                unresolved.update(re.findall(r"cxxbridge1\$[A-Za-z0-9_$]+", line))
        if unresolved != {symbol}:
            raise RuntimeError(
                f"optional {label} client + {client_version} ops failed for wrong "
                f"reason: expected unresolved {symbol}, got {sorted(unresolved)}; "
                + link.stderr[:1000]
            )
        print(
            f"optional {client_version} client + {label} ops: rejected with "
            f"unresolved {symbol}"
        )


def build_rust_probe(
    repo: Path,
    workdir: Path,
    label: str,
    cxx_path: Path,
    cpp_dir: Path,
    env: dict[str, str],
    target_dir: Path,
) -> None:
    probe = workdir / "rust" / label
    (probe / "src").mkdir(parents=True, exist_ok=True)
    (probe / "cpp").mkdir(parents=True, exist_ok=True)
    for name in ("bridge.cc", "cxx_bridge.generated.h", "types.h", "native.cc"):
        shutil.copyfile(cpp_dir / name, probe / "cpp" / name)
    copy_fixture(repo, "probe_build.rs", probe / "build.rs")
    copy_fixture(repo, "rust_probe.rs", probe / "src" / "main.rs")
    copy_fixture(repo, "bridge.rs", probe / "src" / "bridge.rs")
    cxx_path_text = cxx_path.resolve().as_posix().replace('"', '\\"')
    write_text(
        probe / "Cargo.toml",
        '[package]\n'
        f'name = "abi-probe-{label}"\n'
        'version = "0.0.0"\n'
        'edition = "2024"\n'
        'publish = false\n'
        '\n[workspace]\n'
        '\n[dependencies]\n'
        f'cxx = {{ path = "{cxx_path_text}" }}\n'
        '\n[build-dependencies]\n'
        'cc = "1.0"\n',
    )
    probe_env = env.copy()
    probe_env["ABI_CPP_DIR"] = str((probe / "cpp").resolve())
    run(
        [
            "cargo",
            "run",
            "--offline",
            "--manifest-path",
            str(probe / "Cargo.toml"),
            "--target-dir",
            str(target_dir),
        ],
        env=probe_env,
        echo=True,
    )
    print(f"Rust probe {label}: build, link, and run OK")


def main() -> None:
    script_repo = Path(__file__).resolve().parents[2]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=script_repo)
    parser.add_argument("--baseline", default=DEFAULT_BASELINE)
    parser.add_argument(
        "--optional-v1-rev",
        default=DEFAULT_OPTIONAL_V1_REV,
        help="local git revision containing the unversioned v1 STD_OPTIONAL_OPS",
    )
    parser.add_argument("--current-cli", type=Path)
    parser.add_argument("--baseline-cli", type=Path)
    parser.add_argument("--clang", default="clang++")
    parser.add_argument("--nm", default="llvm-nm")
    parser.add_argument("--workdir", type=Path, default=DEFAULT_WORKDIR)
    parser.add_argument("--target-dir", type=Path, default=DEFAULT_TARGET_DIR)
    args = parser.parse_args()

    repo = args.repo.resolve()
    if not (repo / "Cargo.toml").is_file():
        raise RuntimeError(f"not a cxx repository: {repo}")
    workdir = args.workdir if args.workdir.is_absolute() else repo / args.workdir
    workdir = workdir.resolve()
    target_dir = (
        args.target_dir if args.target_dir.is_absolute() else repo / args.target_dir
    )
    target_dir = target_dir.resolve()
    guarded = {
        repo,
        repo.parent,
        repo / "target",
        repo / "target" / "close-abi",
        target_dir,
    }
    if workdir in guarded:
        raise RuntimeError(f"refusing to clean unsafe workdir: {workdir}")

    env = offline_env()
    clang = resolve_tool(args.clang, "clang++")
    nm = resolve_tool(args.nm, "llvm-nm")
    fixtures = repo / "tests" / "abi"
    bridge_input = fixtures / "bridge.rs"
    if not bridge_input.is_file():
        raise RuntimeError(f"missing bridge input: {bridge_input}")

    baseline = run(
        ["git", "-C", str(repo), "rev-parse", "--verify", f"{args.baseline}^{{commit}}"],
        env=env,
    ).stdout.strip()
    v1_rev = run(
        [
            "git",
            "-C",
            str(repo),
            "rev-parse",
            "--verify",
            f"{args.optional_v1_rev}^{{commit}}",
        ],
        env=env,
    ).stdout.strip()
    head = run(["git", "-C", str(repo), "rev-parse", "HEAD"], env=env).stdout.strip()
    print(f"repo: {repo}")
    print(f"HEAD: {head}")
    print(f"baseline: {baseline}")
    print(f"optional v1 revision: {v1_rev}")

    if workdir.exists():
        shutil.rmtree(workdir)
    workdir.mkdir(parents=True)
    (workdir / "rust").mkdir()
    shutil.copyfile(repo / "include" / "cxx.h", workdir / "rust" / "cxx.h")

    print("\n== build baseline CLI from local git object ==")
    baseline_src = workdir / "baseline-src"
    baseline_archive = workdir / "baseline.tar"
    extract_archive(repo, baseline, baseline_archive, baseline_src)
    baseline_target = workdir / "baseline-target"
    if args.baseline_cli:
        baseline_cli = args.baseline_cli
        if not baseline_cli.is_absolute():
            baseline_cli = repo / baseline_cli
        baseline_cli = baseline_cli.resolve()
        if not baseline_cli.is_file():
            raise RuntimeError(f"baseline CLI not found: {baseline_cli}")
    else:
        run(
            [
                "cargo",
                "build",
                "--offline",
                "--manifest-path",
                str(baseline_src / "Cargo.toml"),
                "-p",
                "cxxbridge-cmd",
                "--target-dir",
                str(baseline_target),
            ],
            env=env,
            echo=True,
        )
        baseline_cli = baseline_target / "debug" / exe_name("cxxbridge")
        if not baseline_cli.is_file():
            raise RuntimeError(f"baseline CLI was not produced: {baseline_cli}")
    print(f"baseline CLI: {baseline_cli}")

    print("\n== build current CLI offline ==")
    if args.current_cli:
        current_cli = args.current_cli
        if not current_cli.is_absolute():
            current_cli = repo / current_cli
        current_cli = current_cli.resolve()
        if not current_cli.is_file():
            raise RuntimeError(f"current CLI not found: {current_cli}")
    else:
        run(
            [
                "cargo",
                "build",
                "--offline",
                "--locked",
                "--manifest-path",
                str(repo / "Cargo.toml"),
                "-p",
                "cxxbridge-cmd",
                "--target-dir",
                str(target_dir),
            ],
            env=env,
            echo=True,
        )
        current_cli = target_dir / "debug" / exe_name("cxxbridge")
        if not current_cli.is_file():
            raise RuntimeError(f"current CLI was not produced: {current_cli}")
    print(f"current CLI: {current_cli}")

    print("\n== 1. old bridge generation: byte-identical header and implementation ==")
    old_dir = workdir / "old"
    new_dir = workdir / "new"
    old_dir.mkdir()
    new_dir.mkdir()
    for cli, directory, label in (
        (baseline_cli, old_dir, "baseline"),
        (current_cli, new_dir, "current"),
    ):
        header = directory / "cxx_bridge.generated.h"
        cc = directory / "bridge.cc"
        run(
            [cli, str(bridge_input), "--header", "-o", str(header)],
            env=env,
        )
        run([cli, str(bridge_input), "-o", str(cc)], env=env)
        copy_fixture(repo, "types.h", directory / "types.h")
        print(f"{label} header sha256={sha256(header)} bytes={header.stat().st_size}")
        print(f"{label} bridge.cc sha256={sha256(cc)} bytes={cc.stat().st_size}")
    for name in ("cxx_bridge.generated.h", "bridge.cc"):
        old_bytes = (old_dir / name).read_bytes()
        new_bytes = (new_dir / name).read_bytes()
        if old_bytes != new_bytes:
            raise RuntimeError(f"generated {name} differs from baseline")
        print(f"generated {name}: byte-identical to baseline")
    old_header_text = (old_dir / "cxx_bridge.generated.h").read_text(encoding="utf-8")
    old_cc_text = (old_dir / "bridge.cc").read_text(encoding="utf-8")
    for label, text in (("old header", old_header_text), ("old bridge.cc", old_cc_text)):
        lines = {line.strip() for line in text.splitlines()}
        if "CXXBRIDGE1_EXTENSIONS_VERSION" in text:
            raise RuntimeError(f"{label} unexpectedly contains extension version guard")
        for forbidden in (
            '#include "rust/cxx.h"',
            "#include <optional>",
        ):
            if forbidden in lines:
                raise RuntimeError(f"{label} unexpectedly includes {forbidden!r}")
    print("old bridge has no extension header, optional, or rust/cxx.h dependency")

    print("\n== 2. bridge symbols: 25 upstream symbols retained and v2 extension ==")
    compile_cpp(
        clang,
        old_dir / "bridge.cc",
        old_dir / "bridge.obj",
        "11",
        [old_dir],
        env,
    )
    compile_cpp(
        clang,
        new_dir / "bridge.cc",
        new_dir / "bridge.obj",
        "11",
        [new_dir],
        env,
    )
    old_symbols = nm_symbol_map(old_dir / "bridge.obj", nm, env)
    new_symbols = nm_symbol_map(new_dir / "bridge.obj", nm, env)
    if len(old_symbols) != 25:
        raise RuntimeError(
            f"baseline old bridge has {len(old_symbols)} symbols, expected 25: "
            + ", ".join(sorted(old_symbols))
        )
    if old_symbols != new_symbols:
        raise RuntimeError(
            "current old-bridge symbols differ: "
            f"missing={sorted(set(old_symbols) - set(new_symbols))} "
            f"extra={sorted(set(new_symbols) - set(old_symbols))}"
        )
    visit = "abi$cxxbridge1$206$visit"
    if old_symbols.get(visit) != "U":
        raise RuntimeError(f"expected undefined Rust callback {visit}, got {old_symbols.get(visit)}")
    defined_old = sum(kind.upper() != "U" for kind in old_symbols.values())
    if defined_old != 24:
        raise RuntimeError(f"expected 24 defined old-bridge symbols, got {defined_old}")
    print(
        f"old bridge: {len(old_symbols)} symbols preserved "
        f"({defined_old} defined, 1 Rust callback import)"
    )

    mixed_dir = workdir / "mixed"
    mixed_dir.mkdir()
    mixed_source = bridge_input.read_text(encoding="utf-8").replace(
        "type Node;", "type Node; fn inspect(opt: &CxxOptional<Node>);"
    )
    if "CxxOptional" not in mixed_source:
        raise RuntimeError("failed to construct mixed bridge input")
    write_text(mixed_dir / "input.rs", mixed_source)
    copy_fixture(repo, "types_mixed.h", mixed_dir / "types.h")
    run(
        [
            current_cli,
            str(mixed_dir / "input.rs"),
            "--header",
            "-o",
            str(mixed_dir / "cxx_bridge.generated.h"),
        ],
        env=env,
    )
    run(
        [
            current_cli,
            str(mixed_dir / "input.rs"),
            "-o",
            str(mixed_dir / "bridge.cc"),
        ],
        env=env,
    )
    mixed_header = (mixed_dir / "cxx_bridge.generated.h").read_text(encoding="utf-8")
    if "CXXBRIDGE1_EXTENSIONS_VERSION != 2" not in mixed_header:
        raise RuntimeError("mixed bridge header does not require extension protocol v2")
    if '#include "rust/cxx.h"' not in mixed_header or "#include <optional>" not in mixed_header:
        raise RuntimeError("mixed bridge header lacks extension runtime or optional include")
    compile_cpp(
        clang,
        mixed_dir / "bridge.cc",
        mixed_dir / "bridge.obj",
        "17",
        [mixed_dir, workdir],
        env,
    )
    mixed_symbols = nm_symbol_map(mixed_dir / "bridge.obj", nm, env)
    if not set(old_symbols) <= set(mixed_symbols):
        raise RuntimeError(
            "mixed bridge dropped old symbols: "
            + ", ".join(sorted(set(old_symbols) - set(mixed_symbols)))
        )
    extra = set(mixed_symbols) - set(old_symbols)
    expected_extra = {
        "abi$cxxbridge1$206$inspect",
        "cxxbridge1$ext$2$std$optional$abi$Node$get",
        "cxxbridge1$ext$2$std$optional$abi$Node$has_value",
    }
    if extra != expected_extra:
        raise RuntimeError(
            f"mixed bridge extra symbols differ: got {sorted(extra)}, "
            f"expected {sorted(expected_extra)}"
        )
    print(
        f"mixed bridge: 25 old symbols preserved, 3 extension symbols added "
        f"({', '.join(sorted(extra))})"
    )

    print("\n== 3. runtime symbols: 321 baseline symbols retained; new symbols v2 ==")
    runtime_dir = workdir / "runtime"
    runtime_dir.mkdir()
    baseline_runtime: dict[str, set[str]] = {}
    current_runtime: dict[str, set[str]] = {}
    for std in ("11", "17"):
        baseline_obj = runtime_dir / f"baseline{std}.obj"
        current_obj = runtime_dir / f"current{std}.obj"
        compile_runtime(clang, baseline_src / "src" / "cxx.cc", baseline_obj, std, env)
        compile_runtime(clang, repo / "src" / "cxx.cc", current_obj, std, env)
        baseline_runtime[std] = defined_symbols(nm_symbol_map(baseline_obj, nm, env))
        current_runtime[std] = defined_symbols(nm_symbol_map(current_obj, nm, env))
        old = baseline_runtime[std]
        new = current_runtime[std]
        if len(old) != 321:
            raise RuntimeError(
                f"baseline runtime C++{std} has {len(old)} symbols, expected 321"
            )
        missing = old - new
        if missing:
            raise RuntimeError(
                f"current runtime C++{std} dropped {len(missing)} baseline symbols: "
                + ", ".join(sorted(missing))
            )
        added = new - old
        bad = sorted(symbol for symbol in added if "$ext$2$" not in symbol)
        if bad:
            raise RuntimeError(
                f"current runtime C++{std} added unversioned symbols: "
                + ", ".join(bad[:20])
            )
        if any("$ext$1$" in symbol for symbol in new):
            raise RuntimeError(f"current runtime C++{std} still contains ext$1$ symbols")
        print(
            f"runtime C++{std}: {len(old)} baseline symbols preserved, "
            f"{len(added)} new symbols all under cxxbridge1$ext$2$"
        )
    header_text = (repo / "include" / "cxx.h").read_text(encoding="utf-8")
    match = re.search(r"^#define CXXBRIDGE1_EXTENSIONS_VERSION\s+(\d+)\s*$", header_text, re.M)
    if not match or match.group(1) != "2":
        raise RuntimeError("include/cxx.h does not define CXXBRIDGE1_EXTENSIONS_VERSION 2")
    print("include/cxx.h: CXXBRIDGE1_EXTENSIONS_VERSION == 2")

    print("\n== 4. C++ old/new object cross-link calls and Point layout ==")
    for label, directory in (("old", old_dir), ("new", new_dir)):
        copy_fixture(repo, "native.cc", directory / "native.cc")
        copy_fixture(repo, "cross_link.cc", directory / "cross_link.cc")
        compile_cpp(
            clang,
            directory / "native.cc",
            directory / "native.obj",
            "11",
            [directory],
            env,
        )
        compile_cpp(
            clang,
            directory / "cross_link.cc",
            directory / "cross_link.obj",
            "11",
            [directory],
            env,
        )
    combos = [
        ("old bridge + new native/driver", old_dir / "bridge.obj", new_dir),
        ("new bridge + old native/driver", new_dir / "bridge.obj", old_dir),
    ]
    for label, bridge_obj, driver_dir in combos:
        exe = workdir / f"cross-{label.split()[0]}-{driver_dir.name}.exe"
        run(
            [
                clang,
                "-std=c++11",
                str(driver_dir / "cross_link.obj"),
                str(driver_dir / "native.obj"),
                str(bridge_obj),
                "-o",
                str(exe),
            ],
            env=env,
        )
        result = run([str(exe)], env=env)
        if "C++ cross-link OK" not in result.stdout:
            raise RuntimeError(f"{label}: unexpected probe output {result.stdout!r}")
        print(f"{label}: link and run OK ({result.stdout.strip()})")

    print("\n== 5. Optional real v1/v2 operation macros and exact mismatch symbols ==")
    v1_source = run(
        ["git", "-C", str(repo), "show", f"{v1_rev}:src/cxx.cc"], env=env
    ).stdout
    v2_source = (repo / "src" / "cxx.cc").read_text(encoding="utf-8")
    v1_macro = extract_optional_macro(v1_source, "v1")
    v2_macro = extract_optional_macro(v2_source, "v2")
    v1_obj, v1_ops = optional_ops_object(clang, nm, workdir, "v1", v1_macro, env)
    v2_obj, v2_ops = optional_ops_object(clang, nm, workdir, "v2", v2_macro, env)
    if any("ext$2$" in symbol for symbol in v1_ops):
        raise RuntimeError("v1 optional operations unexpectedly contain ext$2$")
    if not all("ext$2$" in symbol for symbol in v2_ops):
        raise RuntimeError("v2 optional operations are missing ext$2$")
    if v1_ops & v2_ops:
        raise RuntimeError("v1 and v2 optional operation symbol sets overlap")
    if not v2_ops <= current_runtime["17"]:
        raise RuntimeError(
            "current C++17 runtime is missing v2 optional operations: "
            + ", ".join(sorted(v2_ops - current_runtime["17"]))
        )
    if v1_ops & current_runtime["17"]:
        raise RuntimeError(
            "current C++17 runtime still defines v1 optional operations: "
            + ", ".join(sorted(v1_ops & current_runtime["17"]))
        )
    if v1_ops & current_runtime["11"]:
        raise RuntimeError("current C++11 runtime defines v1 optional operations")
    print(
        f"v1 optional ops: {len(v1_ops)} unversioned symbols; "
        f"v2 optional ops: {len(v2_ops)} ext$2$ symbols; v2 subset of current C++17 runtime"
    )
    for label, ops_obj in (("v1", v1_obj), ("v2", v2_obj)):
        for client_version in ("v1", "v2"):
            run_optional_probe(
                clang,
                workdir,
                label,
                ops_obj,
                client_version,
                should_link=(label == client_version),
                env=env,
            )

    print("\n== 6. Rust/C++ cross-link probes: Point layout and bidirectional calls ==")
    rust_target = workdir / "rust-target"
    build_rust_probe(
        repo,
        workdir,
        "old-rust-new-cpp",
        baseline_src,
        new_dir,
        env,
        rust_target,
    )
    build_rust_probe(
        repo,
        workdir,
        "new-rust-old-cpp",
        repo,
        old_dir,
        env,
        rust_target,
    )

    print("\nABI differential checks passed.")
    print(f"workdir: {workdir}")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"\nFAILED: {error}", file=sys.stderr)
        raise SystemExit(1)
