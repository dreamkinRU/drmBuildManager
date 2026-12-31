"""Fail-closed classifier for reusing a successful previous acceptance.

The caller must independently verify a successful prior run from the SAME PR,
the exact ancestor SHA and an unexpired matching evidence artifact.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tomllib

VERSION_PATHS = ("portable-next/Cargo.toml", "portable-next/Cargo.lock", "portable-next/tauri.conf.json")
CI_ONLY = {
    # Standalone diagnostic workflow; neither path is consumed by product builds.
    ".github/workflows/native-compiler-cache.yml",
    "tools/performance/native_compiler_cache.py",
    ".github/workflows/local-modular.yml",
    ".github/workflows/portable-next.yml",
    "tests/packaging/ci_native_impact.py",
    "tests/packaging/test_ci_native_impact.py",
    "tests/packaging/ci_reuse_pr.cjs",
    "tests/packaging/test_ci_reuse_pr.cjs",
    # UI automation for release delivery, not a native/Builder input.
    "tests/native/preview-uia.ps1",
}
SHA = re.compile(r"[0-9a-f]{40}\Z")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+\Z")


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def version_and_data(commit, path):
    raw = git("show", f"{commit}:{path}")
    if path.endswith(".json"):
        doc = json.loads(raw)
        version = doc.pop("version")
    else:
        doc = tomllib.loads(raw)
        if path.endswith(".toml"):
            version = doc["package"].pop("version")
        else:
            packages = [x for x in doc["package"] if x.get("name") == "drmbuildmanager"]
            if len(packages) != 1:
                raise ValueError("Lockfile Builder package identity ambiguous")
            version = packages[0].pop("version")
    if not isinstance(version, str) or not VERSION.fullmatch(version):
        raise ValueError(f"Invalid semantic version in {path}")
    return version, doc


def classify(base, head):
    if not SHA.fullmatch(base) or not SHA.fullmatch(head) or base == head:
        return False, "Invalid or identical SHAs"
    try:
        changed = git("diff", "--name-only", "--no-renames", base, head, "--").splitlines()
        if not changed:
            return False, "No changes"
        unexpected = [p for p in changed if p not in VERSION_PATHS and p not in CI_ONLY and p != ".github/workflows/studio-production.yml"
                      and p not in ("README.md", "ROADMAP.md") and not p.startswith("docs/")]
        if unexpected:
            return False, "Native/product inputs modified: " + ", ".join(unexpected)
        # Production workflow edits are safe to inherit ONLY if the entire
        # native build/acceptance job and its triggers remain byte-identical.
        # The release-only publish job may change without recompiling Studio.
        release_workflow = ".github/workflows/studio-production.yml"
        if release_workflow in changed:
            old_yml = git("show", f"{base}:{release_workflow}")
            new_yml = git("show", f"{head}:{release_workflow}")
            split = "\n  publish-preview:\n"
            if old_yml.count(split) != 1 or new_yml.count(split) != 1:
                return False, "Production workflow structure cannot be proven"
            if old_yml.split(split)[0] != new_yml.split(split)[0]:
                return False, "Production workflow native job or triggers changed"
        before, after = [], []
        for path in VERSION_PATHS:
            v1, d1 = version_and_data(base, path)
            v2, d2 = version_and_data(head, path)
            if d1 != d2:
                return False, "Non-version change in " + path
            before.append(v1)
            after.append(v2)
        if len(set(before)) != 1 or len(set(after)) != 1:
            return False, "Inconsistent Builder versions"
        if before == after and any(x in VERSION_PATHS for x in changed):
            return False, "Version metadata changed without new version"
        if tuple(map(int, after[0].split("."))) < tuple(map(int, before[0].split("."))):
            return False, "Version downgrade"
        return True, f"Native inputs unchanged; Builder {before[0]} -> {after[0]}"
    except (OSError, ValueError, KeyError, TypeError, json.JSONDecodeError,
            tomllib.TOMLDecodeError, subprocess.CalledProcessError) as error:
        return False, f"Unverifiable input: {error}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--baseline", required=True)
    parser.add_argument("--head", required=True)
    args = parser.parse_args()
    yes, why = classify(args.baseline, args.head)
    print(json.dumps({"reuse": yes, "reason": why}))
