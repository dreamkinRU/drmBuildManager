#!/usr/bin/env python3
"""Read two existing Builder warm-run logs. Does not launch or write anything."""
import argparse
import hashlib
import json
import ntpath
from pathlib import Path
import re
import sys


SHA256 = re.compile(r"[0-9a-f]{64}")
SHA1 = re.compile(r"[0-9a-f]{40}")
NAME = re.compile(r"build-(\d+)-(\d+)\.log")
IDENTITY = re.compile(r"(?m)^\[info\] \[step 0\] Builder v(\d+\.\d+\.\d+) · PID (\d+) · EXE SHA-256 ([0-9a-f]{64})$")
PROBE = re.compile(r"(?m)^\[timing\] \[step 0\] Performance: toolchain (probe|hash) (\S+) (\d+) ms$")
HIT = re.compile(r"(?m)^\[timing\] \[step (\d+)\] Performance: component (\S+) cache decision (\d+) ms; hit=(true|false)$")
CACHED = re.compile(r"(?m)^\[cached\] \[step (\d+)\] (\S+): SHA входов и результатов совпали$")
GROUP_STEPS = {"frontend": [1, 2, 3], "worker": [4, 5, 6, 7], "desktop": [8, 9, 10, 11, 12]}
GROUP_038 = {"frontend": [1, 2, 3], "worker": [4], "desktop": list(range(5, 16))}
GROUP_037 = {"frontend": [1, 2, 3], "stable-runtime": [4], "desktop": [5, 6, 7]}
GROUP_MODULAR = {"frontend": [1, 2, 3], "runtime": [4], "shader": [5], "desktop": [6, 7, 8]}
RUNTIME_FILES = {"drm-stdio-local-worker.exe", "ggml-base.dll", "ggml-cpu.dll", "ggml-vulkan.dll",
                 "ggml.dll", "llama-common.dll", "llama.dll"}
TARGET_MS = 1500


def profile_contract(profile_id, source_sha):
    # The supported shapes are pinned product profiles, not inferred from
    # whatever components happen to appear in an untrusted log.
    if profile_id in ("drmllmstudio", "drmllmstudio-historical"):
        return GROUP_STEPS, 3, 10, None, {"msvc", "glslc", "libclang"}
    if profile_id == "drmllmstudio-stable-037":
        require(source_sha == "270aa252c51de0e52eddd7946573d5f5ef02513a", "Wrong Stable 037 source")
        return GROUP_037, 8, None, "studio-stable-037.json", {"msvc"}
    if profile_id == "drmllmstudio-modular-local":
        require(source_sha == "ebb1389c9bae9424e8907a6a2926a53ac4cc0766", "Wrong modular source")
        return GROUP_MODULAR, 9, None, "studio-preview-745.json", {"msvc"}
    static = {
        "drmllmstudio-stable-038": "e87b15867672b87f578d87f13bb13114972c3edb",
        "drmllmstudio-local-8028501f": "8028501ff9be0f3fefe78aa6fbf3b6cea4298938",
        "drmllmstudio-local-4cddb241": "4cddb241c9590df2bb2d097e0463176c86482de6",
    }
    require(profile_id in static or profile_id == "drmllmstudio-release-" + source_sha,
            "Unsupported Studio profile")
    if profile_id in static:
        require(source_sha == static[profile_id], "Wrong pinned 038 source")
    return GROUP_038, 8, 13, "studio-stable-038.json", {"msvc"}

SIMPLE_TIMINGS = {
    "dependencyPreparationWithoutClangMs": "dependency preparation (without clang)",
    "clangDependencyPreparationMs": "clang/dependency preparation",
    "msvcActivationMs": "MSVC activation (overlapping dependency preparation)",
    "portableEnvironmentMs": "portable environment (remaining wait and assembly)",
    "vulkanDiscoveryMs": "Vulkan discovery",
    "toolchainPreparationMs": "toolchain preparation",
    "toolchainVerificationMs": "toolchain verification",
    "graphInitializationMs": "graph initialization",
    "outputVerificationMs": "output verification",
    "completeProfileMs": "complete profile",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def exactly_one(items, label):
    require(len(items) == 1, f"{label}: expected exactly one record, found {len(items)}")
    return items[0]


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def read_run(log_path, expected_version, expected_sha):
    log_path = log_path.resolve()
    name = NAME.fullmatch(log_path.name)
    require(name is not None, "Expected build-<unix-ns>-<PID>.log")
    timestamp, filename_pid = map(int, name.groups())
    manifest_path = log_path.with_suffix(".manifest.json")
    log_bytes = log_path.read_bytes()
    manifest_bytes = manifest_path.read_bytes()
    log = log_bytes.decode("utf-8-sig").replace("\r\n", "\n")
    manifest = json.loads(manifest_bytes.decode("utf-8-sig"))
    version, pid_str, exe_sha = exactly_one(IDENTITY.findall(log), "Builder identity")
    pid = int(pid_str)
    require(pid == filename_pid and pid > 0, "PID mismatch between log content and filename")
    require(version == expected_version and exe_sha == expected_sha, "Not the published expected EXE")
    require(manifest.get("schemaVersion") == 1 and manifest.get("runId") == log_path.stem.removeprefix("build-"),
            "Manifest schema/runId mismatch")
    require(ntpath.basename(manifest.get("log", "")) == log_path.name, "Manifest log filename mismatch")
    source = manifest["source"]
    profile = manifest["profile"]
    require(manifest.get("status") == "PASS" and manifest.get("error") is None, "Build is not PASS")
    require(source.get("dirty") is False and SHA1.fullmatch(source.get("sha", "")), "Source is dirty or not pinned")
    require(isinstance(source.get("workspace"), str) and source["workspace"], "No source workspace")
    require(isinstance(profile.get("id"), str) and SHA256.fullmatch(profile.get("sha256", "")),
            "Invalid Studio profile identity")
    groups, output_count, production_step, pin, expected_hashes = profile_contract(profile["id"], source["sha"])
    steps = manifest["steps"]
    total = sum(len(numbers) for numbers in groups.values())
    require(len(steps) == total, f"Expected {total} steps for the Studio profile")
    explicit = production_step is not None and steps[production_step - 1].get("productionOnly") is True
    # Older 12-step receipts predate the explicit Production-only flag.
    if groups == GROUP_038:
        require(explicit, "Missing Production-only proof for current profile")
    if explicit:
        test = steps[production_step - 1]
        require(test.get("executable") == "cargo" and "test" in test.get("args", [])
                and f"[skipped] [step {production_step}] Fast: тестовый шаг не выполнялся" in log,
                "Missing Production-only proof")
    expected_cached = []
    for component, numbers in groups.items():
        for n in numbers:
            step = steps[n - 1]
            if groups != GROUP_STEPS or "component" in step:
                require(step.get("component") == component, "Manifest component mismatch")
            skip = explicit and n == production_step
            require(step.get("productionOnly") is not True or skip, "Unexpected Production-only step")
            require(step.get("status") == ("SKIPPED" if skip else "CACHED") and step.get("durationMs") == 0,
                    f"Expected {total} CACHED steps or a verified Production-only skip")
            if not skip:
                expected_cached.append((n, component))
    actual_cached = [(int(n), c) for n, c in CACHED.findall(log)]
    require(actual_cached == expected_cached, f"Log does not confirm the same {total} SHA-verified cache decisions")
    hits = HIT.findall(log)
    require([(int(n), c, hit) for n, c, _, hit in hits] ==
            [(numbers[0], component, "true") for component, numbers in groups.items()],
            "Verified component cache hits required")
    require(manifest.get("toolVersionsStatus") == "RECORDED" and manifest.get("toolVersions"),
            "Missing actual tool versions")
    artifacts = manifest["artifacts"]
    require(len(artifacts) == output_count, f"Expected {output_count} Studio output receipts")
    artifact_map = {}
    for artifact in artifacts:
        path = artifact["path"]
        size = artifact["bytes"]
        digest = artifact["sha256"]
        require(isinstance(path, str) and path and path not in artifact_map, "Duplicate or missing output path")
        require(isinstance(size, int) and not isinstance(size, bool) and size > 0 and SHA256.fullmatch(digest),
                "Output receipt lacks SHA-256 or positive byte count")
        artifact_map[path] = (size, digest)
    if pin:
        expected_assets = RUNTIME_FILES | {"drmLLMstudio.exe"}
        if groups == GROUP_MODULAR:
            expected_assets |= {"drm-shaders.pack"}
        # Reject foreign project paths and duplicate filenames, not just
        # duplicate path strings. Windows paths are case-insensitive.
        # Canonical Windows paths may use the extended-length prefix.
        def normal(path):
            value = ntpath.normcase(ntpath.normpath(path))
            if value.startswith("\\\\?\\unc\\"):
                return "\\\\" + value[8:]
            if value.startswith("\\\\?\\"):
                return value[4:]
            return value
        normalized = normal(source["workspace"])
        prefix = {"studio-stable-037.json": "target/dbm-stable-037/candidate",
                  "studio-stable-038.json": "target/dbm-stable-038/candidate",
                  "studio-preview-745.json": "target/dbm-modular-local/candidate"}[pin]
        directory = normal(ntpath.join(normalized, prefix))
        pinned = json.loads((Path(__file__).resolve().parents[1] / "modular" / pin).read_text(encoding="utf-8"))["assets"]
        by_name = {}
        for path, receipt in artifact_map.items():
            value = normal(path)
            require(value.startswith(normalized.rstrip("\\") + "\\"), "Output outside source workspace")
            require(ntpath.dirname(value) == directory, "Output outside declared candidate directory")
            name = ntpath.basename(path)
            require(name not in by_name, "Duplicate output filename")
            by_name[name] = receipt
        require(set(by_name) == expected_assets, "Unexpected Studio output inventory")
        for name in expected_assets - {"drmLLMstudio.exe"}:
            require(by_name[name] == (pinned[name]["size"], pinned[name]["sha256"]),
                    f"Runtime receipt differs from pin: {name}")
    launch = re.findall(r"(?m)^\[info\] \[step " + str(total) + r"\] Запущен .+$", log)
    require(len(launch) == 1 and not re.search(r"(?m)^\[error\] \[step \d+\] (?:Build failed|Launch rejected):", log),
            "No successful launch command in the log")
    # These are overlapping wall measurements; never sum all probe durations as the total.
    probes = {}
    hashes = {}
    for kind, label, value in PROBE.findall(log):
        (probes if kind == "probe" else hashes).setdefault(label, []).append(int(value))
    require(set(probes) == {"cargo", "rustc", "git", "node", "npm.cmd", "python", "cmake", "ninja"},
            "Missing or unexpected real toolchain probes")
    require(len(probes["cargo"]) in (1, 2) and all(len(v) == 1 for k, v in probes.items() if k != "cargo"),
            "Unexpected Rust invocation/probe counts")
    require(set(hashes) == expected_hashes and all(len(v) == 1 for v in hashes.values()),
            "Missing mandatory toolchain executable-byte hash timings")
    durations = {}
    for key, label in SIMPLE_TIMINGS.items():
        values = re.findall(r"(?m)^\[timing\] \[step \d+\] Performance: " + re.escape(label) + r" (\d+) ms$", log)
        durations[key] = int(exactly_one(values, label))
    require("MSVC: in-process activation cache hit; compiler and SDK validation follows" in log,
            "MSVC activation was not a verified in-process warm cache hit")
    durations["allStepsMs"] = int(exactly_one(re.findall(r"(?m)^\[timing\] \[step " + str(total) + r"\] Все шаги профиля: (\d+) мс$", log), "all steps"))
    require(durations["toolchainVerificationMs"] > 0, "Fixture or missing real verification time")
    require(durations["completeProfileMs"] >= durations["toolchainVerificationMs"] + durations["toolchainPreparationMs"],
            "Inconsistent total/phase timings")
    require(all(v <= durations["toolchainVerificationMs"] for vs in [*probes.values(), *hashes.values()] for v in vs),
            "Subprobe exceeds total verification wall time")
    node_fanout = max(probes[k][0] for k in ("npm.cmd", "python", "cmake", "ninja"))
    candidates = {
        "rustSequentialMs": sum(probes["cargo"]) + probes["rustc"][0],
        "nodeThenLongestFanoutMs": probes["node"][0] + node_fanout,
        "gitMs": probes["git"][0],
        **{f"hash:{k}Ms": v[0] for k, v in hashes.items()},
    }
    fanout = re.findall(r"(?m)^\[timing\] \[step 0\] Performance: toolchain node fanout (\d+) ms$", log)
    if fanout:
        measured = int(exactly_one(fanout, "node fanout"))
        require(max(probes[k][0] for k in ("node", "npm.cmd", "python", "cmake", "ninja")) <= measured <= durations["toolchainVerificationMs"],
                "Inconsistent measured Node fanout duration")
        candidates.pop("nodeThenLongestFanoutMs")
        candidates["nodeFanoutMeasuredMs"] = measured
    # Thread start/finish offsets and uninstrumented work are absent: candidates only.
    report = {
        "log": log_path.name, "logSha256": sha256(log_bytes), "manifestSha256": sha256(manifest_bytes),
        "version": version, "pid": pid, "exeSha256": exe_sha, "sourceSha": source["sha"],
        "profileId": profile["id"], "profileSha256": profile["sha256"], "verifiedCacheSteps": len(actual_cached),
        "outputReceipts": len(artifact_map), "launchCommandRecorded": True,
        "msvcWarmActivationCacheHit": "MSVC: in-process activation cache hit; compiler and SDK validation follows" in log,
        "durationsMs": durations, "probeMs": probes, "hashMs": {k: v[0] for k, v in hashes.items()},
        "componentCacheMs": {comp: int(ms) for _, comp, ms, _ in hits},
        "criticalPathCandidatesMs": dict(sorted(candidates.items(), key=lambda item: (-item[1], item[0]))),
        "remainingTo1000Ms": max(0, durations["completeProfileMs"] - 1000),
        "remainingToTargetMs": max(0, durations["completeProfileMs"] - TARGET_MS),
    }
    identity = (source, profile, artifact_map, manifest["toolVersions"])
    return timestamp, pid, identity, report


def analyze(first, second, wall_ms=None, *, expected_version, expected_sha):
    require(re.fullmatch(r"\d+\.\d+\.\d+", expected_version) and SHA256.fullmatch(expected_sha), "Invalid expected release identity")
    first, second = first.resolve(), second.resolve()
    require(first.parent == second.parent and first != second, "Provide two different logs from the same directory")
    t1, p1, identity1, r1 = read_run(first, expected_version, expected_sha)
    t2, p2, identity2, r2 = read_run(second, expected_version, expected_sha)
    require(p1 == p2 and t1 < t2, "Runs must be chronological in the same Builder PID")
    require(identity1 == identity2, "Source, profile, tool versions or output receipts changed")
    for path in first.parent.glob("build-*.log"):
        match = NAME.fullmatch(path.name)
        if match:
            # Reject an intervening run even if it used another profile or process.
            require(not (t1 < int(match.group(1)) < t2), "An intervening build log exists; use consecutive runs")
    result = {
        "status": "COMPARABLE_WARM_LOGS",
        "scope": "Read-only comparison of Builder-recorded receipts; no new build, live artifact hash or GUI test.",
        "limitations": [
            "PID and matching receipts are evidence, not proof the owner did not restart or copy logs.",
            "Subprobe times overlap; critical path candidates are not a measured scheduler timeline.",
            "completeProfileMs measures execute_profile, not click-to-launch or final receipt checks.",
            "The launch line confirms spawn, not visible Studio readiness; owner must confirm.",
        ],
        "runs": [r1, r2],
        "secondMinusFirstMs": {k: r2["durationsMs"][k] - v for k, v in r1["durationsMs"].items()},
        "bothWarmProfilesAtMost1000Ms": all(r["durationsMs"]["completeProfileMs"] <= 1000 for r in (r1, r2)),
        "targetMs": TARGET_MS,
        "bothWarmProfilesAtMost1500Ms": all(r["durationsMs"]["completeProfileMs"] <= TARGET_MS for r in (r1, r2)),
    }
    if wall_ms is not None:
        require(all(v > 0 for v in wall_ms), "Manual wall times must be positive")
        result["ownerReportedClickToLaunchMs"] = list(wall_ms)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("first_log", type=Path)
    parser.add_argument("second_log", type=Path)
    parser.add_argument("--wall-ms", type=int, nargs=2, metavar=("FIRST", "SECOND"),
                        help="optional owner stopwatch values, not measured by this script")
    parser.add_argument("--expected-version", required=True)
    parser.add_argument("--expected-sha", required=True, help="EXE SHA-256 from independently verified release manifest")
    args = parser.parse_args()
    try:
        result = analyze(args.first_log, args.second_log, args.wall_ms, expected_version=args.expected_version, expected_sha=args.expected_sha)
    except (ValueError, KeyError, TypeError, AttributeError, OSError) as exc:
        print(json.dumps({"status": "REJECTED", "reason": str(exc)}, ensure_ascii=True), file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2, ensure_ascii=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
