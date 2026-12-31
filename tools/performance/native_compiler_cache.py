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
    measure(label, ["sccache", "cl.exe", "/nologo", "/c", "/O2",
                    *flags, "/Foprobe.obj", "probe.cpp"], root, env, records, expected)
    if not obj.is_file():
        raise AssertionError("Compiler returned no object")
    # Use the actual linker and run the resulting program, not just timestamps.
    run(["cl.exe", "/nologo", f"/DEXPECT={value}", "verify.cpp", "probe.obj",
         "/Feverify.exe"], root, env)
    run([root / "verify.exe"], root, env)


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


def rust_case(root, label, env, records, value, expected=None, flags=None):
    target = root / "target"
    if target.exists():
        shutil.rmtree(target)  # Only the disposable fixture, never a shared cache.
    scoped = dict(env, CARGO_TARGET_DIR=str(target), RUSTC_WRAPPER=shutil.which("sccache"),
                  CARGO_INCREMENTAL="0", CARGO_LOG="cargo::core::compiler::fingerprint=info",
                  RUSTFLAGS=flags or "")
    measure(label, ["cargo", "build", "--release", "--locked", "--offline"],
            root, scoped, records, expected)
    (root / "verify.rs").write_text(
        f"fn main() {{ assert_eq!(cache_probe::value(), {value}); }}\n")
    run(["rustc", "--edition=2021", "verify.rs", "--extern",
         f"cache_probe={target / 'release/libcache_probe.rlib'}",
         "-L", f"dependency={target / 'release/deps'}", "-o", "verify.exe"], root, env)
    run([root / "verify.exe"], root, env)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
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
                    "SCCACHE_CONF", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CL", "_CL_"):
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
