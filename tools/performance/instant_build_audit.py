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
LAUNCH = re.compile(r"(?m)^\[info\] \[step 12\] Запущен .+$")
GROUP_STEPS = {"frontend": [1, 2, 3], "worker": [4, 5, 6, 7], "desktop": [8, 9, 10, 11, 12]}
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
    require(profile.get("id") == "drmllmstudio" and SHA256.fullmatch(profile.get("sha256", "")), "Not the 12-step Studio profile")
    steps = manifest["steps"]
    # Старые журналы содержат 12 CACHED. В новой схеме только cargo test (#10) пропущен.
    explicit = len(steps) == 12 and steps[9].get("productionOnly") is True
    if explicit:
        require(steps[9].get("executable") == "cargo" and "test" in steps[9].get("args", [])
                and "[skipped] [step 10] Fast: тестовый шаг не выполнялся" in log, "Missing Production-only proof")
    require(len(steps) == 12 and all(step.get("status") == ("SKIPPED" if explicit and n == 10 else "CACHED")
            and step.get("durationMs") == 0 for n, step in enumerate(steps, 1)),
            "Expected 12 CACHED steps or 11 CACHED and a verified Production-only skip")
    expected_cached = [(n, comp) for comp, numbers in GROUP_STEPS.items() for n in numbers if not explicit or n != 10]
    actual_cached = [(int(n), c) for n, c in CACHED.findall(log)]
    require(actual_cached == expected_cached, "Log does not confirm the same 12 SHA-verified cache decisions")
    hits = HIT.findall(log)
    require([(int(n), c, hit) for n, c, _, hit in hits] == [(1, "frontend", "true"), (4, "worker", "true"), (8, "desktop", "true")],
            "Three verified component cache hits required")
    require(manifest.get("toolVersionsStatus") == "RECORDED" and manifest.get("toolVersions"),
            "Missing actual tool versions")
    artifacts = manifest["artifacts"]
    require(len(artifacts) == 3, "Expected three Studio output receipts")
    artifact_map = {}
    for artifact in artifacts:
        path = artifact["path"]
        size = artifact["bytes"]
        digest = artifact["sha256"]
        require(isinstance(path, str) and path and path not in artifact_map, "Duplicate or missing output path")
        require(isinstance(size, int) and not isinstance(size, bool) and size > 0 and SHA256.fullmatch(digest),
                "Output receipt lacks SHA-256 or positive byte count")
        artifact_map[path] = (size, digest)
    require(len(LAUNCH.findall(log)) == 1 and not re.search(r"(?m)^\[error\] \[step \d+\] (?:Build failed|Launch rejected):", log),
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
    require(set(hashes) == {"msvc", "glslc", "libclang"} and all(len(v) == 1 for v in hashes.values()),
            "Missing mandatory toolchain executable-byte hash timings")
    durations = {}
    for key, label in SIMPLE_TIMINGS.items():
        values = re.findall(r"(?m)^\[timing\] \[step \d+\] Performance: " + re.escape(label) + r" (\d+) ms$", log)
        durations[key] = int(exactly_one(values, label))
    require("MSVC: in-process activation cache hit; compiler and SDK validation follows" in log,
            "MSVC activation was not a verified in-process warm cache hit")
    durations["allStepsMs"] = int(exactly_one(re.findall(r"(?m)^\[timing\] \[step 12\] Все шаги профиля: (\d+) мс$", log), "all steps"))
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
