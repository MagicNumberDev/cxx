#!/usr/bin/env python3
"""Run the committed downstream crates with a real, offline Cargo Git dependency.

Requires Python 3.11+ with the tarfile data filter, Git, Cargo and a populated
crates.io sparse cache.
Windows needs permission to create symlinks (e.g. Developer Mode).

    python tests/git_consumer.py
    python tests/git_consumer.py --rev HEAD --features unicode20,expected23 --keep

Each run gets a fresh Cargo home, workspace and build directory under target/s10.
Use --keep to inspect the generated manifests, Cargo.lock and metadata.json.
"""

from __future__ import annotations

import argparse
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target" / "s10"
CONSUMER = "cxx-extension-consumer"
OWNER = "composition-owner"
FORK = {"cxx", "cxx-build", "cxxbridge-macro", "cxxbridge-flags", "cxxbridge-cmd"}


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


def offline_env(run: Path) -> dict[str, str]:
    env = {
        key: value for key, value in os.environ.items()
        if not key.upper().endswith("_PROXY")
        and not key.upper().startswith(("GIT_", "CARGO_"))
    }
    tmp = run / "tmp"
    tmp.mkdir()
    env.update(
        CARGO_HOME=str(run / "home"), CARGO_TARGET_DIR=str(run / "build"),
        CARGO_NET_OFFLINE="true", RUSTUP_AUTO_INSTALL="0",
        GIT_ALLOW_PROTOCOL="file", GIT_CONFIG_GLOBAL=os.devnull,
        GIT_CONFIG_NOSYSTEM="1", GIT_NO_LAZY_FETCH="1", GIT_NO_REPLACE_OBJECTS="1",
        GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0",
        TMP=str(tmp), TEMP=str(tmp), TMPDIR=str(tmp),
    )
    if os.name == "nt" and "/EHsc" not in env.get("CXXFLAGS", "").split():
        env["CXXFLAGS"] = (env.get("CXXFLAGS", "") + " /EHsc").strip()
    return env


def cargo_git_id(url: str) -> str:
    """Cargo's short_hash of the canonical file URL, for seeding git/db only.

    Even a file URL needs a pre-existing bare database in offline mode.
    Cargo 1.88 uses Rust's StableSipHasher128 (1-3), folding its two words
    into a little-endian u64. Cargo itself creates the working checkout.
    """
    mask = (1 << 64) - 1

    def rotate(x: int, n: int) -> int:
        return ((x << n) & mask) | (x >> (64 - n))

    a, b = 0x736F6D6570736575, 0x646F72616E646F6D ^ 0xEE
    c, d = 0x6C7967656E657261, 0x7465646279746573

    def compress() -> None:
        nonlocal a, b, c, d
        a, c = (a + b) & mask, (c + d) & mask
        b, d = rotate(b, 13) ^ a, rotate(d, 16) ^ c
        a = (rotate(a, 32) + d) & mask
        c = (c + b) & mask
        d, b = rotate(d, 21) ^ a, rotate(b, 17) ^ c
        c = rotate(c, 32)

    canonical = url.removesuffix(".git")
    data = canonical.encode() + b"\xff"  # Rust str hash terminator
    data += bytes(7 - len(data) % 8) + bytes([len(data) % 256])
    for i in range(0, len(data), 8):
        word = int.from_bytes(data[i:i + 8], "little")
        d ^= word
        compress()
        a ^= word
    c ^= 0xEE
    for _ in range(3):
        compress()
    low = a ^ b ^ c ^ d
    b ^= 0xDD
    for _ in range(3):
        compress()
    high = a ^ b ^ c ^ d
    suffix = ((3 * low + high) & mask).to_bytes(8, "little").hex()
    return canonical.rsplit("/", 1)[1] + "-" + suffix


def seed_registry(home: Path, packages: list[dict]) -> None:
    # Copy only the locked public index entries and crate archives. Never share
    # mutable cache files, user Cargo configuration or credentials with the test.
    registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
    indexes = list((registry / "index").glob("index.crates.io-*"))
    require(bool(indexes), f"No offline crates.io sparse index in {registry}")
    for index in indexes:
        entries = [index / "config.json"]
        for pkg in packages:
            if not pkg.get("source", "").startswith("registry+"):
                continue
            name = pkg["name"].lower()
            prefix = str(len(name)) if len(name) < 3 else (
                f"3/{name[0]}" if len(name) == 3 else f"{name[:2]}/{name[2:4]}"
            )
            entries.append(index / ".cache" / prefix / name)
            entries.append(registry / "cache" / index.name / f"{pkg['name']}-{pkg['version']}.crate")
        for src in entries:
            if src.is_file():
                dst = home / "registry" / src.relative_to(registry)
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(src, dst)


def prepare_consumer(archive: bytes, workspace: Path, url: str, rev: str) -> dict:
    with tarfile.open(fileobj=io.BytesIO(archive)) as files:
        files.extractall(workspace, filter="data")
    for parent in (workspace, *workspace.parents):
        for name in ("config", "config.toml"):
            config = parent / ".cargo" / name
            require(not config.exists(), f"Refusing inherited Cargo settings from {config}")
    for directory in (workspace, workspace / "owner"):
        manifest = directory / "Cargo.toml"
        text = manifest.read_text(encoding="utf-8")
        doc = tomllib.loads(text)
        require(not (doc.keys() & {"patch", "replace"}), f"Dependency override in {manifest}")
        for section, name in [("dependencies", "cxx"), ("build-dependencies", "cxx-build")]:
            dep = doc[section][name]
            original = f'path = "{dep.pop("path")}"'
            require(text.count(original) == 1, f"Unexpected {name} declaration in {manifest}")
            text = text.replace(original, f'git = "{url}", rev = "{rev}"')
            dep.update(git=url, rev=rev)
        require(tomllib.loads(text) == doc, f"Unexpected manifest changes in {manifest}")
        manifest.write_text(text, encoding="utf-8", newline="\n")
    return tomllib.loads((workspace / "Cargo.toml").read_text(encoding="utf-8"))


def verify_graph(
    meta: dict, lock: list[dict], workspace: Path, source: str, features: set[str]
) -> Path:
    require(Path(meta["workspace_root"]).resolve() == workspace, "Unexpected workspace root")
    packages = {pkg["name"]: pkg for pkg in meta["packages"]}
    require({CONSUMER, OWNER, "cxx"} <= packages.keys(), "Missing consumer, owner or runtime")
    require(set(meta["workspace_members"]) == {packages[n]["id"] for n in (CONSUMER, OWNER)},
            "Unexpected workspace membership")
    for name, root in [(CONSUMER, workspace), (OWNER, workspace / "owner")]:
        require(Path(packages[name]["manifest_path"]).resolve() == root / "Cargo.toml",
                f"Unexpected local source for {name}")
    for label, entries in [("Cargo.lock", lock), ("metadata", meta["packages"])]:
        for name in sorted(FORK):
            sources = [p.get("source") for p in entries if p["name"] == name]
            # Newer Cargo versions omit cfg(any()) packages from the resolved
            # graph. The lock and cxx's dependency declaration still pin the CLI.
            if name == "cxxbridge-cmd" and label == "metadata" and not sources:
                sources = [dep["source"] for dep in packages["cxx"]["dependencies"]
                           if dep["name"] == name and dep["target"] == "cfg(any())"]
            require(sources == [source], f"{label}: unexpected {name} sources {sources}")
        local = sorted(p["name"] for p in entries if not p.get("source"))
        require(local == sorted([CONSUMER, OWNER]), f"{label}: unexpected path crates {local}")
    require([p["name"] for p in meta["packages"] if p["links"] == "cxxbridge1"] == ["cxx"],
            "Expected a single cxxbridge1 runtime")
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    enabled = nodes[packages[CONSUMER]["id"]]["features"]
    require(features.issubset(enabled), f"Missing requested features, resolved {enabled}")
    for name in (CONSUMER, OWNER):
        node = nodes[packages[name]["id"]]
        edges = {(dep["pkg"], kind["kind"]) for dep in node["deps"] for kind in dep["dep_kinds"]}
        for target, kind in [("cxx", None), ("cxx-build", "build"), (OWNER, None)]:
            if target != name:
                require((packages[target]["id"], kind) in edges, f"Missing {name} -> {target}")
    checkout = Path(packages["cxx"]["manifest_path"]).resolve().parent
    for name in FORK & packages.keys():
        path = Path(packages[name]["manifest_path"]).resolve()
        require(path.is_relative_to(checkout), f"{name} outside the runtime checkout")
    print(f"Cargo.lock + metadata: {', '.join(sorted(FORK))}\n{source}", flush=True)
    print(f"{CONSUMER} + {OWNER}: shared cxx and cxx-build, one cxxbridge1", flush=True)
    return checkout


def exercise(args: argparse.Namespace, run: Path) -> None:
    env = offline_env(run)
    home, workspace = run / "home", run / "consumer"

    def git(cwd: Path, *cmd: str) -> bytes:
        return subprocess.check_output(["git", *cmd], cwd=cwd, env=env)

    def cargo(*cmd: str) -> bytes:
        print("+ cargo", *cmd, flush=True)
        return subprocess.check_output(["cargo", *cmd], cwd=workspace, env=env)

    commit = git(ROOT, "rev-parse", "--verify", "--end-of-options", args.rev + "^{commit}")
    rev = commit.decode().strip()
    require(bool(re.fullmatch("[0-9a-f]{40}", rev)), "Expected a full Git commit ID")
    url = ROOT.as_uri()
    require(url.startswith("file:///"), "Expected a local repository")
    print(f"Offline Git consumer at {rev} in {run}", flush=True)
    archive = git(ROOT, "archive", "--format=tar", rev + ":consumer")
    manifest = prepare_consumer(archive, workspace, url, rev)
    features = {f for arg in args.features for f in arg.replace(",", " ").split()}
    unknown = features - manifest.get("features", {}).keys()
    require(not unknown, f"Unknown consumer features: {sorted(unknown)}")
    flags = ["--features", ",".join(sorted(features))] if features else []
    lockfile = workspace / "Cargo.lock"
    original = tomllib.loads(lockfile.read_text(encoding="utf-8"))["package"]
    seed_registry(home, original)
    db = home / "git" / "db" / cargo_git_id(url)
    db.mkdir(parents=True)
    git(db, "init", "--bare", "--quiet")
    git(db, "fetch", "--no-tags", "--no-write-fetch-head", "--depth=1", url, rev)

    # Let Cargo resolve the Git packages and update the committed path lockfile.
    # Every subsequent build uses that exact resolution, including examples.
    metadata = cargo("metadata", "--offline", "--format-version=1", *flags)
    (run / "metadata.json").write_bytes(metadata)
    lock = tomllib.loads(lockfile.read_text(encoding="utf-8"))["package"]
    source = f"git+{url}?rev={rev}#{rev}"
    checkout = verify_graph(json.loads(metadata), lock, workspace, source, features)
    expected = [dict(p, source=source) if p["name"] in FORK else p for p in original]
    require(lock == expected, "Cargo changed more than the five Git sources in Cargo.lock")
    require(checkout.parent == home / "git" / "checkouts" / db.name, "Not a Cargo Git checkout")
    top = git(checkout, "rev-parse", "--show-toplevel").decode().strip()
    require(Path(top).resolve() == checkout, "Missing checkout repository")
    require(git(checkout, "rev-parse", "HEAD").decode().strip() == rev, "Wrong checkout revision")

    # Cargo's libgit2 can write mode 120000 blobs as text on Windows. Restore
    # only the links in this disposable checkout using Git for Windows.
    tree = git(checkout, "ls-tree", "-rz", "HEAD").decode().split("\0")
    links = [entry.split("\t", 1)[1] for entry in tree if entry.startswith("120000 ")]
    missing = [path for path in links if not (checkout / path).is_symlink()]
    symlinks = ("-c", "core.symlinks=true")
    if missing and os.name == "nt":
        git(checkout, *symlinks, "checkout-index", "--force", "--", *missing)
    for path in links:
        link = checkout / path
        require(link.is_symlink() and link.exists() and link.resolve().is_relative_to(checkout),
                f"Invalid Git symlink {link}. On Windows, enable Developer Mode.")
    git(checkout, *symlinks, "diff", "--quiet", "--no-ext-diff", "HEAD", "--")
    print(f"Verified {checkout}: {len(links)} links ({len(missing)} restored), clean tree",
          flush=True)
    output = cargo("run", "--frozen", "--bin", CONSUMER, *flags)
    require(output.splitlines()[-1:] == [b"ok"], f"Unexpected consumer output: {output!r}")
    print(f"{CONSUMER}: ok", flush=True)
    for example in manifest.get("example", []):
        if set(example.get("required-features", [])) <= features:
            cargo("run", "--frozen", "--example", example["name"], *flags)
            print(f"{example['name']}: ok", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--rev", default="HEAD", help="local commit to test (default: HEAD)")
    parser.add_argument("--features", action="extend", nargs="+", default=[],
                        help="comma or space separated consumer features, repeatable")
    parser.add_argument("--keep", action="store_true", help="keep the isolated test directory")
    args = parser.parse_args()
    require(WORK.resolve() == WORK, f"Refusing redirected test directory {WORK}")
    WORK.mkdir(parents=True, exist_ok=True)
    if args.keep:
        exercise(args, Path(tempfile.mkdtemp(dir=WORK)))
    else:
        with tempfile.TemporaryDirectory(dir=WORK) as tmp:
            exercise(args, Path(tmp))


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, subprocess.CalledProcessError) as err:
        sys.exit(f"git consumer: {err}")
