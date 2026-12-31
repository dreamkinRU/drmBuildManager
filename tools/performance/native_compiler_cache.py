"""Isolated Windows compiler-cache experiment; never touches product or user caches."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time


def run(args, cwd, env, capture=False):
    result = subprocess.run([str(x) for x in args], cwd=cwd, env=env, check=True,
                            text=True, errors="replace", capture_output=capture)
    return result.stdout if capture else None


def stats(text):
    counters = {}
    for key in ("Cache hits", "Cache misses", "Non-cacheable compilations"):
        match = re.search(r"^" + key + r"\s+([0-9]+)\s*$", text, re.M)
        if match:
            counters[key] = int(match[1])
    if not {"Cache hits", "Cache misses"} <= counters.keys():
        raise ValueError(f"Unrecognized sccache stats:\n{text}")
    return counters


def measure(label, command, cwd, env, records, expected=None):
    before = stats(run(["sccache", "--show-stats"], cwd, env, True))
    start = time.monotonic()
    run(command, cwd, env)
    elapsed = round((time.monotonic() - start) * 1000)
    after = stats(run(["sccache", "--show-stats"], cwd, env, True))
    delta = {key: value - before.get(key, 0) for key, value in after.items()}
    row = {"case": label, "compile_ms": elapsed, **delta}
    records.append(row)
    print(json.dumps(row), flush=True)
    if expected == "hit" and delta["Cache hits"] < 1:
        raise AssertionError(f"{label}: forced compilation did not hit cache")
    if expected == "miss" and (delta["Cache misses"] < 1 or delta["Cache hits"] != 0):
        raise AssertionError(f"{label}: changed input did not invalidate cache")
    return delta


def cpp_fixture(root, n=17):
    root.mkdir()
    (root / "value.h").write_text(f"#define CACHE_VALUE {n}\n")
    (root / "probe.cpp").write_text(
        '#include "value.h"\n#ifndef BONUS\n#define BONUS 0\n#endif\n'
        'extern "C" int probe() { return CACHE_VALUE + BONUS; }\n')
    (root / "verify.cpp").write_text(
        'extern "C" int probe();\nint main() { return probe() == EXPECT ? 0 : 1; }\n')


def cpp_case(root, label, env, records, flags, value, expected=None):
    obj = root / "probe.obj"
    obj.unlink(missing_ok=True)
    delta = measure(label, ["sccache", "cl.exe", "/nologo", "/c", "/O2",
                    *flags, "/Foprobe.obj", "probe.cpp"], root, env, records)
    if not obj.is_file():
        raise AssertionError("Compiler returned no object")
    # Use the actual linker and run the resulting program, not just timestamps.
    run(["cl.exe", "/nologo", f"/DEXPECT={value}", "verify.cpp", "probe.obj",
         "/Feverify.exe"], root, env)
    run([root / "verify.exe"], root, env)
    if expected == "hit" and delta["Cache hits"] != 1:
        raise AssertionError(f"{label}: expected exactly one cache hit")
    if expected == "miss" and (delta["Cache misses"] != 1 or delta["Cache hits"] != 0):
        raise AssertionError(f"{label}: changed input did not invalidate cache")


def ninja_objects(build):
    log = build / ".ninja_log"
    if not log.exists():
        return []
    return [line for line in log.read_text().splitlines()
            if len(line.split("\t")) == 5 and line.split("\t")[3].endswith(".obj")]


def cmake_case(root, env, records):
    root.mkdir()
    (root / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\nproject(cache_probe LANGUAGES CXX)\n"
        "add_executable(probe first.cpp second.cpp)\n")
    (root / "value.h").write_text("#define CACHE_VALUE 17\n")
    (root / "first.cpp").write_text(
        '#include "value.h"\nint value() { return CACHE_VALUE; }\n')
    (root / "second.cpp").write_text(
        "#include <cstdlib>\nint value(); int main(int argc, char** argv) { return argc == 2 && value() == std::atoi(argv[1]) ? 0 : 1; }\n")
    build = root / "build"
    start = time.monotonic()
    run(["cmake", "-S", root, "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
         "-DCMAKE_CXX_COMPILER=cl.exe", "-DCMAKE_CXX_COMPILER_LAUNCHER=sccache"], root, env)
    records.append({"case": "cmake-configure", "ms": round((time.monotonic()-start)*1000)})
    for label, count in (("ninja-cold", 2), ("ninja-warm", 0), ("ninja-ui-only", 0),
                         ("ninja-header-change", 1)):
        if label == "ninja-ui-only":
            (root / "ui.txt").write_text("unrelated frontend input")
        if label == "ninja-header-change":
            (root / "value.h").write_text("#define CACHE_VALUE 23\n")
        before = len(ninja_objects(build))
        measure(label, ["ninja", "-C", build, "-d", "explain", "-v"], root, env, records)
        delta = len(ninja_objects(build)) - before
        records[-1]["cpp_objects"] = delta
        if delta != count:
            raise AssertionError(f"{label}: expected {count} C++ objects, found {delta}")
        run([build / "probe.exe", "23" if label == "ninja-header-change" else "17"], root, env)
    # Show exact configure inputs in the CI log, not the environment or secrets.
    for line in (build / "CMakeCache.txt").read_text().splitlines():
        if line.startswith(("CMAKE_CXX_COMPILER:", "CMAKE_CXX_FLAGS_RELEASE:",
                            "CMAKE_CXX_COMPILER_LAUNCHER:", "CMAKE_HOME_DIRECTORY:")):
            print(line)


def rust_fixture(root):
    root.mkdir()
    (root / "src").mkdir()
    (root / "Cargo.toml").write_text(
        '[package]\nname = "cache_probe"\nversion = "0.1.0"\nedition = "2021"\n')
    (root / "src/lib.rs").write_text("pub fn value() -> u32 { 17 }\n")


def rust_case(root, label, env, records, value, expected=None, flags=None, manifest_guard=False):
    target = root / "target"
    if target.exists():
        shutil.rmtree(target)  # Only the disposable fixture, never a shared cache.
    scoped = dict(env, CARGO_TARGET_DIR=str(target), RUSTC_WRAPPER=shutil.which("sccache"),
                  CARGO_INCREMENTAL="0", CARGO_LOG="cargo::core::compiler::fingerprint=info",
                  RUSTFLAGS=flags if isinstance(flags, str) else "")
    if isinstance(flags, list):
        scoped["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    measure(label, ["cargo", "build", "--release", "--locked", "--offline"],
            root, scoped, records, expected)
    guard = ""
    if manifest_guard:
        guard = f'assert_eq!(std::path::Path::new(cache_probe::manifest()), std::path::Path::new(r#"{root}"#));'
    (root / "verify.rs").write_text(
        f"fn main() {{ assert_eq!(cache_probe::value(), {value}); {guard} }}\n")
    run(["rustc", "--edition=2021", "verify.rs", "--extern",
         f"cache_probe={target / 'release/libcache_probe.rlib'}",
         "-L", f"dependency={target / 'release/deps'}", "-o", "verify.exe"], root, env)
    run([root / "verify.exe"], root, env)


def normalized_env(env, root):
    return dict(env, SCCACHE_BASEDIRS=str(root),
                SCCACHE_BASEDIRS_GIT_ROOT="false",
                SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS="CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH,OUT_DIR")


def cpp_paths(root, env, records):
    # Explicit, per-compile roots. Do not normalize the SDK, compiler or machine.
    a, b = root / "normalized-cpp-a", root / "normalized-cpp-b"
    cpp_fixture(a)
    cpp_fixture(b)
    cpp_case(a, "cpp-normalized-cold", normalized_env(env, a), records, [], 17, "miss")
    cpp_case(b, "cpp-normalized-cross-root", normalized_env(env, b), records, [], 17, "hit")
    header = b / "value.h"
    old = header.stat()
    header.write_text("#define CACHE_VALUE 23\n")
    # Same size and timestamps: hash contents, not just file metadata.
    os.utime(header, ns=(old.st_atime_ns, old.st_mtime_ns))
    cpp_case(b, "cpp-normalized-header-change", normalized_env(env, b), records, [], 23, "miss")
    cpp_case(b, "cpp-normalized-flags-change", normalized_env(env, b), records, ["/DBONUS=1"], 24, "miss")


def cmake_paths(root, env, records):
    # Real CMake/Ninja command lines include absolute source paths. Test those, not just cl.
    for name in ("normalized-cmake-a", "normalized-cmake-b"):
        src = root / name
        src.mkdir()
        (src / "CMakeLists.txt").write_text(
            "cmake_minimum_required(VERSION 3.20)\nproject(relocation LANGUAGES CXX)\n"
            "add_executable(probe first.cpp second.cpp)\n")
        (src / "first.cpp").write_text('int value() { return 73; }\n')
        (src / "second.cpp").write_text('int value(); int main() { return value() == 73 ? 0 : 1; }\n')
        build = src / "build"
        scoped = normalized_env(env, src)
        run(["cmake", "-S", src, "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
             "-DCMAKE_CXX_COMPILER=cl.exe", "-DCMAKE_CXX_COMPILER_LAUNCHER=sccache"], src, scoped)
        d = measure(name, ["ninja", "-C", build, "-d", "explain", "-v"], src, scoped, records)
        if name.endswith("-b") and d["Cache hits"] != 2:
            raise AssertionError("CMake relocated build did not recover both objects")
        run([build / "probe.exe"], src, env)



def cpp_path_semantics(root, env, records):
    # Guard path-valued runtime data: normalizing hash inputs is not rewriting output.
    # Compare __FILE__ from cached object with a native uncached compiler at each path.
    for name in ("cpp-path-a", "cpp-path-b"):
        src = root / name
        src.mkdir()
        (src / "file.cpp").write_text('#include <cstdio>\nint main() { std::puts(__FILE__); }\n')
        # Compile executable in two steps to make sccache handle the object.
        scoped = normalized_env(env, src)
        measure(name, ["sccache", "cl.exe", "/nologo", "/c", "/O2", "/FC", "/Focached.obj",
                       src / "file.cpp"], src, scoped, records)
        run(["cl.exe", "/nologo", "cached.obj", "/Fecached.exe"], src, env)
        run(["cl.exe", "/nologo", "/FC", src / "file.cpp", "/Feuncached.exe"], src, env)
        cached = run([src / "cached.exe"], src, env, True).strip()
        uncached = run([src / "uncached.exe"], src, env, True).strip()
        result = cached == uncached
        records.append({"case": name + "-file-semantics", "matches_uncached": result})
        print(json.dumps(records[-1]), flush=True)
        # Report an unsafe cache hit explicitly; never authorize this mode for arbitrary code.
        if not result:
            strict = dict(env, SCCACHE_BASEDIRS="", SCCACHE_BASEDIRS_GIT_ROOT="false")
            measure(name + "-strict-fallback", ["sccache", "cl.exe", "/nologo", "/c", "/O2",
                    "/FC", "/Fostrict.obj", src / "file.cpp"], src, strict, records)
            run(["cl.exe", "/nologo", "strict.obj", "/Festrict.exe"], src, env)
            if run([src / "strict.exe"], src, env, True).strip() != uncached:
                raise AssertionError("Strict C++ path-preserving fallback failed")


def rust_paths(root, env, records):
    a, b = root / "normalized-rust-a", root / "normalized-rust-b"
    rust_fixture(a)
    rust_fixture(b)
    for path in (a, b):
        run(["cargo", "generate-lockfile", "--offline"], path, env)
    def rcase(path, label, val, expected, extra=None, guard=False):
        rust_case(path, label, normalized_env(env, path), records, val, expected,
                  [f"--remap-path-prefix={path}=/dbm/source", *(extra or [])], manifest_guard=guard)
    rcase(a, "rust-normalized-cold", 17, "miss")
    rcase(b, "rust-normalized-cross-root", 17, "hit")
    (b / "src/lib.rs").write_text("pub fn value() -> u32 { 23 }\n")
    rcase(b, "rust-normalized-source-change", 23, "miss")
    rcase(b, "rust-normalized-flags-change", 23, "miss", ["-C", "opt-level=1"])
    for path in (a, b):
        (path / "src/lib.rs").write_text(
            'pub fn value() -> u32 { 47 }\npub fn manifest() -> &\'static str { env!("CARGO_MANIFEST_DIR") }\n')
        rcase(path, "rust-verbatim-manifest-" + path.name[-1], 47, "miss", guard=True)
    records.append({"case": "rust-verbatim-manifest-semantics", "matches_uncached": True})


def header_search_paths(root, env, records):
    a, b = root / "shadow-a", root / "shadow-b"
    original_value, shadow_value = 61, 31
    for src in (a, b):
        cpp_fixture(src, n=original_value)
        (src / "include").mkdir()
        (src / "value.h").rename(src / "include/value.h")
    cpp_case(a, "cpp-shadow-cold", normalized_env(env, a), records, ["/Iinclude"], original_value, "miss")
    cpp_case(b, "cpp-shadow-cross-root", normalized_env(env, b), records, ["/Iinclude"], original_value, "hit")
    (b / "value.h").write_text(f"#define CACHE_VALUE {shadow_value}\n")
    cpp_case(b, "cpp-shadow-new-priority-header", normalized_env(env, b), records,
             ["/Iinclude"], shadow_value, "miss")


def path_probe(root, env, records, cpp_safe=False):
    failures = []
    cases = (cpp_paths, cmake_paths, cpp_path_semantics, header_search_paths) if cpp_safe else (
        cpp_paths, cmake_paths, cpp_path_semantics, rust_paths)
    if cpp_safe:
        env = dict(env, SCCACHE_DIRECT="false")
    for case in cases:
        try:
            case(root, env, records)
        except (AssertionError, subprocess.CalledProcessError) as error:
            failures.append(case.__name__)
            records.append({"case": case.__name__, "status": "FAIL", "error": str(error)})
            print(json.dumps(records[-1]), flush=True)
    if failures:
        raise AssertionError("Relocation failures: " + ", ".join(failures))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--mode", choices=("baseline", "paths", "cpp-safe", "cpp-shadow"), default="cpp-shadow")
    args = parser.parse_args()
    output = args.output.resolve()
    records = []
    if os.name != "nt":
        raise RuntimeError("Run on Windows x64 with MSVC, Cargo and sccache")
    with tempfile.TemporaryDirectory(prefix="dbm-compiler-probe-") as work:
        root = Path(work)
        env = os.environ.copy()
        for key in ("SCCACHE_GHA_ENABLED", "SCCACHE_RECACHE", "SCCACHE_BUCKET",
                    "SCCACHE_REDIS", "SCCACHE_MEMCACHED", "SCCACHE_AZURE_CONNECTION_STRING",
                    "SCCACHE_CONF", "SCCACHE_BASEDIRS", "SCCACHE_BASEDIRS_GIT_ROOT",
                    "SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS", "SCCACHE_DIRECT", "CARGO_ENCODED_RUSTFLAGS",
                    "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CL", "_CL_"):
            env.pop(key, None)
        with socket.socket() as port:
            port.bind(("127.0.0.1", 0))
            env["SCCACHE_SERVER_PORT"] = str(port.getsockname()[1])
        env["SCCACHE_DIR"] = str(root / "compiler-cache")
        env["SCCACHE_CACHE_SIZE"] = "256M"
        env["SCCACHE_CONF"] = str(root / "isolated-sccache.toml")
        Path(env["SCCACHE_CONF"]).write_text("")
        versions = {tool: run(cmd, root, env, True).strip() for tool, cmd in (
            ("sccache", ["sccache", "--version"]), ("rustc", ["rustc", "-vV"]),
            ("cargo", ["cargo", "--version"]), ("cmake", ["cmake", "--version"]),
            ("ninja", ["ninja", "--version"]))}
        versions.update(msvc=os.environ.get("VCToolsVersion"), sdk=os.environ.get("WindowsSDKVersion"))
        run(["sccache", "--start-server"], root, env)
        try:
            if args.mode == "cpp-shadow":
                header_search_paths(root, dict(env, SCCACHE_DIRECT="false"), records)
            elif args.mode in ("paths", "cpp-safe"):
                path_probe(root, env, records, cpp_safe=args.mode == "cpp-safe")
            else:
                a, b = root / "cpp-a", root / "cpp-b"
                cpp_fixture(a)
                cpp_fixture(b)
                cpp_case(a, "cpp-cold", env, records, [], 17, "miss")
                cpp_case(a, "cpp-warm", env, records, [], 17, "hit")
                cpp_case(b, "cpp-new-worktree", env, records, [], 17)
                (b / "value.h").write_text("#define CACHE_VALUE 23\n")
                cpp_case(b, "cpp-header-change", env, records, [], 23, "miss")
                cpp_case(b, "cpp-flags-change", env, records, ["/DBONUS=1"], 24, "miss")
                cpp_case(b, "cpp-z7-cold", env, records, ["/Z7"], 23)
                cpp_case(b, "cpp-z7-warm", env, records, ["/Z7"], 23)
                cmake_case(root / "cmake", env, records)
                a, b = root / "rust-a", root / "rust-b"
                rust_fixture(a)
                rust_fixture(b)
                for path in (a, b):
                    run(["cargo", "generate-lockfile", "--offline"], path, env)
                rust_case(a, "rust-cold", env, records, 17, "miss")
                rust_case(a, "rust-warm", env, records, 17, "hit")
                rust_case(b, "rust-new-worktree", env, records, 17)
                (b / "src/lib.rs").write_text("pub fn value() -> u32 { 23 }\n")
                rust_case(b, "rust-source-change", env, records, 23, "miss")
                rust_case(b, "rust-flags-change", env, records, 23, "miss", "-C opt-level=1")
                # Cross-worktree and /Z7 are diagnostic, not automatically treated as hits.
        finally:
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_text(json.dumps({"versions": versions, "cases": records}, indent=2))
            run(["sccache", "--stop-server"], root, env)


if __name__ == "__main__":
    main()
