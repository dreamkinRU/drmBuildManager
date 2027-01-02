#!/usr/bin/env python3
from __future__ import annotations

import argparse
import ast
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path, PurePosixPath

SCHEMA = "drm.rc-manifest.v1"
PLAN_SCHEMA = "drm.stable-promotion-plan.v1"
MANIFEST_NAME = "rc-manifest.json"
CHECKSUM_NAME = "RC-SHA256SUMS.txt"
RELEASE_COMMAND = "Готовим релиз"
REQUIRED_GATES = {"fast", "production", "native", "profile", "review"}
PUBLICATION_GATES = REQUIRED_GATES | {"physical"}
PUBLICATION_LOCK = "stable-publication-global"
TRUSTED_ASSOCIATIONS = {"OWNER", "MEMBER", "COLLABORATOR"}
PHYSICAL_SCHEMA = "drm.physical-evidence.v2"
REVIEW_SCHEMA = "drm.rc-review.v1"
HEX40 = re.compile(r"[0-9a-f]{40}\Z")
HEX64 = re.compile(r"[0-9a-f]{64}\Z")
ARTIFACT_DIGEST = re.compile(r"sha256:[0-9a-f]{64}\Z")
SEMVER = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\Z")
CYCLE_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}\Z")
RELEASE_TAG = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}\Z")
CI_PREFIXES = (
    ".github/workflows/",
    ".github/ci/",
    ".github/actions/",
    "tools/release/",
    "tools/engineering/",
    "tests/packaging/",
)
CI_FILES = {"scripts/release_diff.py"}


class ReleaseError(ValueError):
    pass


class PublicationError(ReleaseError):
    mutation_started = True


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ReleaseError(message)


def digest(path: Path) -> str:
    require(path.is_file() and not path.is_symlink(), f"Not a regular file: {path}")
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def safe_path(value: str) -> PurePosixPath:
    path = PurePosixPath(value)
    require(bool(value) and not path.is_absolute() and ".." not in path.parts and "\\" not in value, f"Unsafe path: {value!r}")
    require(not path.parts or ":" not in path.parts[0], f"Unsafe drive path: {value!r}")
    require(value not in {".", ""}, f"Unsafe path: {value!r}")
    return path


def inside(root: Path, value: str) -> Path:
    path = safe_path(value)
    return root.joinpath(*path.parts)


def write_json(path: Path, value: object) -> None:
    require(not path.is_symlink(), f"Refusing symlink output: {path}")
    path.parent.mkdir(parents=True, exist_ok=True)
    encoded = json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n"
    temporary = path.with_name(path.name + ".tmp")
    require(not temporary.is_symlink(), f"Refusing symlink temporary output: {temporary}")
    temporary.write_text(encoded, encoding="utf-8")
    os.replace(temporary, path)


def read_json(path: Path) -> object:
    require(path.is_file() and not path.is_symlink(), f"Invalid JSON file: {path}")
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, UnicodeError) as error:
        raise ReleaseError(f"Invalid JSON in {path}: {error}") from error


def inventory(root: Path, excluded: set[str] | None = None) -> list[dict[str, object]]:
    require(root.is_dir() and not root.is_symlink(), f"Invalid artifact directory: {root}")
    excluded = excluded or set()
    records: list[dict[str, object]] = []
    for path in sorted(root.rglob("*"), key=lambda item: item.as_posix()):
        relative = path.relative_to(root).as_posix()
        safe_path(relative)
        require(not path.is_symlink(), f"Symlink in artifact: {relative}")
        if path.is_dir():
            continue
        require(path.is_file(), f"Non-regular artifact entry: {relative}")
        if relative in excluded:
            continue
        records.append({"path": relative, "bytes": path.stat().st_size, "sha256": digest(path)})
    require(records, f"Empty artifact directory: {root}")
    names = [str(record["path"]) for record in records]
    require(len({name.casefold() for name in names}) == len(names), "Case-insensitive duplicate artifact path")
    return records


def version_tuple(value: str) -> tuple[int, int, int]:
    match = SEMVER.fullmatch(value)
    require(match is not None, f"Invalid semantic version: {value!r}")
    return tuple(int(part) for part in match.groups())


def classify_paths(paths: list[str]) -> dict[str, object]:
    require(bool(paths), "No changed paths")
    normalized = [path.replace("\\", "/") for path in paths]
    docs = all(path.startswith("docs/") or PurePosixPath(path).suffix.lower() in {".md", ".markdown", ".rst"} for path in normalized)
    ci = all(path.startswith(CI_PREFIXES) or path in CI_FILES for path in normalized)
    if docs:
        route = "docs"
    elif ci:
        route = "ci"
    elif all(not path.startswith("docs/") and not path.startswith(CI_PREFIXES) and path not in CI_FILES for path in normalized):
        route = "product"
    else:
        route = "mixed"
    return {
        "route": route,
        "heavy_required": route in {"product", "mixed"},
        "rc_required": route != "docs",
        "changed_files": len(normalized),
    }


def changed_files(base: str, head: str) -> list[str]:
    require(HEX40.fullmatch(base) is not None and HEX40.fullmatch(head) is not None, "Full base and head SHA required")
    result = subprocess.run(
        ["git", "diff", "--name-only", "--diff-filter=ACMRD", f"{base}...{head}"],
        text=True,
        capture_output=True,
    )
    require(result.returncode == 0, f"Changed-file diff failed: {result.stderr.strip()}")
    return sorted({line.strip() for line in result.stdout.splitlines() if line.strip()})


def dev_check(base: str, head: str, root: Path) -> dict[str, object]:
    paths = changed_files(base, head)
    report = classify_paths(paths)
    selected = f"{base}...{head}"
    result = subprocess.run(["git", "diff", "--check", selected], cwd=root, text=True, capture_output=True)
    require(result.returncode == 0, f"git diff --check failed: {result.stderr.strip()}")
    tested: list[str] = []
    for relative in paths:
        path = inside(root, relative)
        if not path.exists():
            continue
        suffix = path.suffix.lower()
        if suffix == ".py":
            ast.parse(path.read_text(encoding="utf-8"), filename=relative)
        elif suffix == ".json":
            read_json(path)
        elif suffix in {".js", ".mjs", ".cjs"}:
            result = subprocess.run(["node", "--check", str(path)], cwd=root, text=True, capture_output=True)
            require(result.returncode == 0, f"Node syntax check failed for {relative}: {result.stderr.strip()}")
        if path.name.startswith("test_") and suffix == ".py" and relative.startswith(CI_PREFIXES):
            result = subprocess.run(
                [sys.executable, "-m", "unittest", "discover", "-s", str(path.parent), "-p", path.name],
                cwd=root,
                text=True,
                capture_output=True,
            )
            require(result.returncode == 0, f"Targeted test failed for {relative}:\n{result.stdout}\n{result.stderr}")
            tested.append(relative)
    # DEV UI changes must execute their cheap Node regressions, not only syntax checks.
    ui_tests = set()
    if any(p.startswith("portable-next/ui/") or p == "tools/release/rc_release.py" for p in paths):
        ui_tests.update(("tests/packaging/test_dev_mode_ui.cjs",
                         "tests/packaging/test_dev_runtime.cjs",
                         "tests/packaging/test_dev_ux_state.cjs"))
    if any(p in {"portable-next/ui/app.js", "portable-next/src/app_update.rs"} for p in paths):
        ui_tests.add("tests/packaging/test_one_click_update_ui.cjs")
    ui_tests.update(p for p in paths if p.startswith("tests/packaging/test_") and p.endswith(".cjs"))
    if any(p.startswith("tools/qa/drm-acceptance") for p in paths):
        ui_tests.add("tools/qa/drm-acceptance.static.test.mjs")
    for relative in sorted(ui_tests):
        path = inside(root, relative)
        require(path.is_file(), f"Required DEV UI regression missing: {relative}")
        result = subprocess.run(["node", "--test", str(path)], cwd=root, text=True, capture_output=True)
        require(result.returncode == 0, f"Targeted test failed for {relative}:\n{result.stdout}\n{result.stderr}")
        tested.append(relative)
    # Native Rust scope is a separate, explicit verification gate.
    # A cheap Linux scope check is not a Windows/MSVC compilation.
    rust_paths = sorted(p for p in paths if p.startswith("portable-next/") and (p.endswith(".rs") or p.rsplit("/", 1)[-1] in {"Cargo.toml", "Cargo.lock"}))
    report["rust_changed_files"] = rust_paths
    report["rust_verification"] = "REQUIRED" if rust_paths or ".github/workflows/dev-candidate.yml" in paths else "NOT_REQUIRED"
    report["targeted_tests"] = tested
    report["status"] = "PASS"
    return report


def authorize(actor: str, owner: str, ref: str, command: str, stage: str) -> None:
    require(actor == owner and bool(actor), "Repository owner approval required")
    require(command == RELEASE_COMMAND, "Exact owner command required: Готовим релиз")
    require(ref == "refs/heads/develop", f"{stage} requires an integrated develop revision")


def api(repo: str, path: str) -> object:
    result = subprocess.run(["gh", "api", f"repos/{repo}/{path}"], text=True, capture_output=True)
    require(result.returncode == 0, f"GitHub API read failed for {path}: {result.stderr.strip()}")
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ReleaseError(f"Invalid GitHub API JSON for {path}: {error}") from error


def evaluate_run(
    run: dict[str, object],
    jobs: list[dict[str, object]],
    artifacts: list[dict[str, object]],
    workflow: str,
    source_sha: str,
    owner: str,
    repo: str,
    job_prefix: str,
    required_steps: list[str],
    gates: list[str],
    artifact_requests: list[tuple[int, str]],
    expected_artifact_digests: list[str],
) -> dict[str, object]:
    require(HEX40.fullmatch(source_sha) is not None, "Invalid source SHA")
    require(run.get("status") == "completed" and run.get("conclusion") == "success", "Run is not successfully completed")
    require(run.get("event") == "workflow_dispatch", "Manual owner run required")
    require(str(run.get("head_sha", "")).lower() == source_sha, "Run source SHA mismatch")
    require(str(run.get("path", "")).split("@")[0] == workflow, "Run workflow mismatch")
    head_repository = run.get("head_repository") or {}
    require(isinstance(head_repository, dict) and head_repository.get("full_name") == repo, "Run repository mismatch")
    actor = run.get("actor") or {}
    require(isinstance(actor, dict) and actor.get("login") == owner, "Run owner mismatch")
    trigger = run.get("triggering_actor") or {}
    require(isinstance(trigger, dict) and trigger.get("login") == owner, "Run triggering actor mismatch")
    require(run.get("head_branch") == "develop", "Run must be dispatched on develop")
    require(bool(gates) and len(gates) == len(set(gates)), "Invalid gate list")
    matching_jobs = [job for job in jobs if str(job.get("name", "")) == job_prefix or str(job.get("name", "")).startswith(job_prefix + " (")]
    require(matching_jobs, f"Required job missing: {job_prefix}")
    for job in matching_jobs:
        require(job.get("conclusion") == "success", f"Required job did not succeed: {job.get('name')}")
        steps = job.get("steps") or []
        require(isinstance(steps, list), "Invalid job steps")
        by_name = {str(step.get("name")): step for step in steps if isinstance(step, dict)}
        require(all(by_name.get(step, {}).get("conclusion") == "success" for step in required_steps), f"Required successful steps missing: {job.get('name')}: {required_steps}")
    require(not expected_artifact_digests or len(expected_artifact_digests) == len(artifact_requests), "Artifact digest count mismatch")
    artifact_records: list[dict[str, object]] = []
    for index, (artifact_id, name) in enumerate(artifact_requests):
        matches = [artifact for artifact in artifacts if artifact.get("id") == artifact_id]
        require(len(matches) == 1, f"Artifact metadata missing or ambiguous: {artifact_id}")
        artifact = matches[0]
        require(artifact.get("name") == name, f"Artifact name mismatch: {artifact_id}")
        require(artifact.get("expired") is False, f"Artifact expired: {artifact_id}")
        require(isinstance(artifact.get("size_in_bytes"), int) and artifact["size_in_bytes"] > 0, f"Empty artifact: {artifact_id}")
        require(ARTIFACT_DIGEST.fullmatch(str(artifact.get("digest", ""))) is not None, f"Artifact digest missing: {artifact_id}")
        if expected_artifact_digests:
            require(artifact.get("digest") == expected_artifact_digests[index], f"Artifact digest mismatch: {artifact_id}")
        workflow_run = artifact.get("workflow_run") or {}
        require(isinstance(workflow_run, dict), "Artifact workflow run missing")
        require(workflow_run.get("id") == run.get("id"), f"Artifact run mismatch: {artifact_id}")
        require(str(workflow_run.get("head_sha", "")).lower() == source_sha, f"Artifact source mismatch: {artifact_id}")
        artifact_records.append({
            "id": artifact_id,
            "name": name,
            "digest": artifact["digest"],
            "bytes": artifact["size_in_bytes"],
        })
    selected_jobs = [{
        "id": job.get("id"),
        "name": job.get("name"),
        "conclusion": job.get("conclusion"),
        "labels": job.get("labels"),
        "runner_name": job.get("runner_name"),
        "steps": [{"name": step.get("name"), "conclusion": step.get("conclusion"), "number": step.get("number")} for step in job.get("steps", []) if isinstance(step, dict) and step.get("name") in required_steps],
    } for job in matching_jobs]
    return {
        "status": "PASS",
        "source_sha": source_sha,
        "gates": gates,
        "run": {
            "id": run.get("id"),
            "attempt": run.get("run_attempt"),
            "url": run.get("html_url"),
            "workflow": workflow,
            "event": run.get("event"),
            "actor": actor.get("login"),
        },
        "jobs": selected_jobs,
        "artifacts": artifact_records,
    }


def verify_run(args: argparse.Namespace) -> dict[str, object]:
    run = api(args.repo, f"actions/runs/{args.run_id}")
    jobs_response = api(args.repo, f"actions/runs/{args.run_id}/jobs?per_page=100")
    require(isinstance(run, dict) and isinstance(jobs_response, dict), "Invalid run API response")
    jobs = jobs_response.get("jobs")
    require(isinstance(jobs, list), "Invalid jobs API response")
    artifacts: list[dict[str, object]] = []
    requests: list[tuple[int, str]] = []
    for value in args.artifact:
        artifact_id, separator, name = value.partition(":")
        require(bool(separator) and artifact_id.isdigit() and int(artifact_id) > 0 and bool(name), f"Invalid artifact binding: {value}")
        requests.append((int(artifact_id), name))
    for artifact_id, _ in requests:
        artifact = api(args.repo, f"actions/artifacts/{artifact_id}")
        require(isinstance(artifact, dict), "Invalid artifact API response")
        artifacts.append(artifact)
    proof = evaluate_run(
        run,
        jobs,
        artifacts,
        args.workflow,
        args.source_sha.lower(),
        args.owner,
        args.repo,
        args.job,
        args.step,
        args.gate,
        requests,
        args.expected_artifact_digest,
    )
    require(int(run["id"]) == args.run_id, "Run ID mismatch")
    return proof


def load_proofs(paths: list[str], source_sha: str) -> list[dict[str, object]]:
    proofs: list[dict[str, object]] = []
    gates: set[str] = set()
    for value in paths:
        proof = read_json(Path(value))
        require(isinstance(proof, dict) and proof.get("status") == "PASS", f"Proof is not PASS: {value}")
        require(proof.get("source_sha") == source_sha, f"Proof source mismatch: {value}")
        proof_gates = proof.get("gates")
        require(isinstance(proof_gates, list) and proof_gates, f"Proof gates missing: {value}")
        require(not gates.intersection(proof_gates), "Duplicate gate evidence")
        gates.update(str(gate) for gate in proof_gates)
        proofs.append(proof)
    require(gates == REQUIRED_GATES, f"Required gates missing: {sorted(REQUIRED_GATES - gates)}")
    return proofs


def checksum_text(records: list[dict[str, object]]) -> str:
    return "".join(f"{record['sha256']}  {record['path']}\n" for record in sorted(records, key=lambda item: str(item["path"])))


def create_manifest(args: argparse.Namespace) -> dict[str, object]:
    source_sha = args.source_sha.lower()
    require(HEX40.fullmatch(source_sha) is not None, "Invalid source SHA")
    require(HEX40.fullmatch(args.tree_sha) is not None, "Invalid tree SHA")
    require(HEX40.fullmatch(args.recipe_sha) is not None, "Invalid recipe SHA")
    require(HEX40.fullmatch(args.environment_recipe_sha) is not None, "Invalid environment recipe SHA")
    require(CYCLE_ID.fullmatch(args.cycle_id) is not None, "Invalid cycle ID")
    version_tuple(args.version)
    require(args.root.is_dir() and not args.root.is_symlink(), "RC root must be a regular directory")
    root = args.root.resolve()
    require(not (root / MANIFEST_NAME).exists() and not (root / CHECKSUM_NAME).exists(), "RC output already exists")
    proofs = load_proofs(args.proof, source_sha)
    payload = inventory(root)
    require(all(record["path"] not in {MANIFEST_NAME, CHECKSUM_NAME} for record in payload), "Reserved RC path in payload")
    (root / CHECKSUM_NAME).write_text(checksum_text(payload), encoding="ascii", newline="\n")
    files = inventory(root, {MANIFEST_NAME})
    manifest = {
        "schema": SCHEMA,
        "project": args.project,
        "channel": "RC",
        "cycle_id": args.cycle_id,
        "source_sha": source_sha,
        "tree_sha": args.tree_sha,
        "version": args.version,
        "recipe": {"path": args.recipe, "blob_sha": args.recipe_sha},
        "environment_recipe": {"path": args.environment_recipe, "blob_sha": args.environment_recipe_sha},
        "gates": [{"name": gate, "status": "PASS"} for gate in sorted(REQUIRED_GATES)],
        "provenance": proofs,
        "payload": payload,
        "files": files,
        "compilation": "EXACTLY_ONCE_IN_PRODUCTION",
    }
    manifest_path = root / MANIFEST_NAME
    write_json(manifest_path, manifest)
    return {
        "status": "PASS",
        "manifest": MANIFEST_NAME,
        "manifest_sha256": digest(manifest_path),
        "payload_files": len(payload),
        "gates": sorted(REQUIRED_GATES),
    }


def verify_manifest(root: Path, expected_sha256: str, project: str, cycle_id: str, source_sha: str, version: str) -> dict[str, object]:
    require(root.is_dir() and not root.is_symlink(), "RC root must be a regular directory")
    require(HEX64.fullmatch(expected_sha256) is not None, "Invalid manifest SHA-256")
    manifest_path = root / MANIFEST_NAME
    require(digest(manifest_path) == expected_sha256, "RC manifest SHA-256 mismatch")
    manifest = read_json(manifest_path)
    require(isinstance(manifest, dict), "Invalid RC manifest")
    require(manifest.get("schema") == SCHEMA and manifest.get("channel") == "RC", "Invalid RC schema or channel")
    require(manifest.get("project") == project, "RC project mismatch")
    require(manifest.get("cycle_id") == cycle_id, "RC cycle mismatch")
    require(manifest.get("source_sha") == source_sha, "RC source mismatch")
    require(manifest.get("version") == version, "RC version mismatch")
    require(manifest.get("compilation") == "EXACTLY_ONCE_IN_PRODUCTION", "RC compilation contract mismatch")
    gates = manifest.get("gates")
    require(isinstance(gates, list), "RC gates missing")
    require({gate.get("name") for gate in gates if isinstance(gate, dict) and gate.get("status") == "PASS"} == REQUIRED_GATES, "RC gates are incomplete")
    payload = manifest.get("payload")
    files = manifest.get("files")
    require(isinstance(payload, list) and isinstance(files, list) and payload, "RC inventory missing")
    actual_payload = inventory(root, {MANIFEST_NAME, CHECKSUM_NAME})
    require(actual_payload == payload, "RC payload inventory or SHA-256 mismatch")
    actual_files = inventory(root, {MANIFEST_NAME})
    require(actual_files == files, "RC file inventory or SHA-256 mismatch")
    require((root / CHECKSUM_NAME).read_text(encoding="ascii") == checksum_text(payload), "RC checksum inventory mismatch")
    proofs = manifest.get("provenance")
    require(isinstance(proofs, list) and proofs, "RC provenance missing")
    for proof in proofs:
        require(isinstance(proof, dict) and proof.get("status") == "PASS" and proof.get("source_sha") == source_sha, "RC provenance mismatch")
    return manifest


def rollback_dry_run(baseline: Path, payload: list[dict[str, object]], candidate_root: Path) -> dict[str, object]:
    baseline_records = inventory(baseline)
    baseline_names = {str(record["path"]) for record in baseline_records}
    with tempfile.TemporaryDirectory(prefix="drm-rollback-dry-run-") as temporary:
        root = Path(temporary)
        for record in baseline_records:
            target = inside(root, str(record["path"]))
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(inside(baseline, str(record["path"])), target)
        sentinel = root / "user-data.sentinel"
        sentinel.write_bytes(b"preserve")
        for record in payload:
            name = str(record["path"])
            target = inside(root, name)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(inside(candidate_root, name), target)
            for current in sorted(root.rglob("*"), reverse=True):
                if current.is_file():
                    relative = current.relative_to(root).as_posix()
                    if relative not in baseline_names and relative != "user-data.sentinel":
                        current.unlink()
            for baseline_record in baseline_records:
                name = str(baseline_record["path"])
                restore = inside(root, name)
                restore.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(inside(baseline, name), restore)
            require(inventory(root, {"user-data.sentinel"}) == baseline_records, "Rollback inventory mismatch")
            require(sentinel.read_bytes() == b"preserve", "Rollback changed user data")
    return {"status": "PASS", "network_writes": 0, "user_data_preserved": True, "baseline_files": len(baseline_records)}


def verify_baseline_manifest(path: Path, tag: str, version: str, records: list[dict[str, object]], primary_asset: str | None = None) -> dict[str, object] | None:
    if tag == "latest" or path.suffix.lower() == ".json":
        value = read_json(path)
        require(isinstance(value, dict) and value.get("version") == version, "Stable baseline version mismatch")
        if tag != "latest":
            require(tag == f"v{version}", "Stable tag and version mismatch")
        return value
    require(tag == f"v{version}", "Stable tag and version mismatch")
    require(path.name.casefold() == "sha256sums.txt", "Unsupported Stable baseline manifest")
    try:
        lines = path.read_text(encoding="ascii").splitlines()
    except UnicodeError as error:
        raise ReleaseError(f"Stable checksum manifest is not ASCII: {error}") from error
    require(lines, "Stable checksum manifest is empty")
    by_name = {str(record["path"]): record for record in records}
    seen: set[str] = set()
    for line in lines:
        match = re.fullmatch(r"([0-9a-f]{64}) [ *](.+)", line)
        require(match is not None, "Invalid Stable checksum line")
        name = match.group(2)
        require(safe_path(name).as_posix() == name and name.casefold() not in {item.casefold() for item in seen}, "Unsafe or duplicate Stable checksum path")
        record = by_name.get(name)
        require(record is not None and record["sha256"] == match.group(1), f"Stable checksum mismatch: {name}")
        seen.add(name)
    require(primary_asset is None or primary_asset in seen, "Primary asset missing from Stable checksum manifest")
    return None


def same_release(left: object, right: object) -> bool:
    """Скачивание во время проверки меняет только статистику, не состав выпуска."""
    def snapshot(value: dict) -> dict:
        if not isinstance(value.get("assets"), list):
            return value
        assets = [{k: v for k, v in item.items() if k != "download_count"}
                  if isinstance(item, dict) else item for item in value["assets"]]
        return {**value, "assets": assets}

    return isinstance(left, dict) and isinstance(right, dict) and snapshot(left) == snapshot(right)


def create_plan(args: argparse.Namespace) -> dict[str, object]:
    require(args.candidate_root.is_dir() and not args.candidate_root.is_symlink(), "Candidate root must be a regular directory")
    require(args.baseline_root.is_dir() and not args.baseline_root.is_symlink(), "Baseline root must be a regular directory")
    candidate_root = args.candidate_root.resolve()
    manifest = verify_manifest(candidate_root, args.manifest_sha256.lower(), args.project, args.cycle_id, args.source_sha.lower(), args.version)
    baseline = args.baseline_root.resolve()
    before = read_json(args.baseline_before)
    after = read_json(args.baseline_after)
    require(isinstance(before, dict) and same_release(before, after), "Stable baseline changed during dry-run")
    require(before.get("id") == args.baseline_id, "Stable baseline ID mismatch")
    require(before.get("draft") is False and before.get("prerelease") is False, "Stable baseline is not published Stable")
    require(before.get("tag_name") == args.baseline_tag, "Stable baseline tag mismatch")
    baseline_manifest = inside(baseline, args.baseline_manifest)
    require(digest(baseline_manifest) == args.baseline_manifest_sha256.lower(), "Stable baseline manifest SHA-256 mismatch")
    baseline_records = inventory(baseline)
    verify_baseline_manifest(baseline_manifest, args.baseline_tag, args.baseline_version, baseline_records)
    require(version_tuple(args.version) > version_tuple(args.baseline_version), "Stable downgrade forbidden")
    rollback = rollback_dry_run(baseline, manifest["payload"], candidate_root)
    payload = manifest["payload"]
    plan = {
        "schema": PLAN_SCHEMA,
        "status": "DRY_RUN_PASS",
        "project": args.project,
        "cycle_id": args.cycle_id,
        "source_sha": args.source_sha.lower(),
        "version": args.version,
        "candidate_manifest_sha256": args.manifest_sha256.lower(),
        "candidate_sha256": {str(record["path"]): record["sha256"] for record in payload},
        "baseline": {
            "id": args.baseline_id,
            "tag": args.baseline_tag,
            "version": args.baseline_version,
            "manifest_sha256": args.baseline_manifest_sha256.lower(),
            "files": baseline_records,
        },
        "same_sha256": True,
        "zero_rebuild": True,
        "publication": "NOT_RUN_DRY_RUN_ONLY",
        "network_writes": 0,
        "rollback": rollback,
    }
    write_json(args.output, plan)
    return plan


def release_tag(value: str) -> str:
    require(RELEASE_TAG.fullmatch(value) is not None, f"Invalid release tag: {value!r}")
    return value


def release_asset(release: dict[str, object], name: str) -> dict[str, object] | None:
    assets = release.get("assets") or []
    require(isinstance(assets, list), "Invalid release assets")
    matches = [asset for asset in assets if isinstance(asset, dict) and asset.get("name") == name]
    require(len(matches) <= 1, f"Ambiguous release asset: {name}")
    if not matches:
        return None
    asset = matches[0]
    digest_value = str(asset.get("digest", ""))
    require(ARTIFACT_DIGEST.fullmatch(digest_value) is not None, f"Release asset digest missing: {name}")
    require(isinstance(asset.get("id"), int) and isinstance(asset.get("size"), int), f"Release asset identity missing: {name}")
    return {"id": asset["id"], "name": name, "digest": digest_value, "bytes": asset["size"]}


def require_asset_cas(release: dict[str, object], release_id: int, name: str, expected: dict[str, object] | None) -> None:
    require(release.get("id") == release_id, f"Release ID changed before asset mutation: {name}")
    require(release_asset(release, name) == expected, f"Asset CAS mismatch: {name}")


def require_release_payload(release: dict[str, object], payload: list[dict[str, object]]) -> None:
    assets = release.get("assets") or []
    require(isinstance(assets, list) and len(assets) == len(payload), "Published asset inventory mismatch")
    for record in payload:
        name = str(record["path"])
        asset = release_asset(release, name)
        require(asset is not None, f"Published asset missing: {name}")
        require(asset["digest"] == f"sha256:{record['sha256']}" and asset["bytes"] == record["bytes"], f"Published asset digest mismatch: {name}")


class GhGitHubTransport:
    def get(self, repo: str, path: str) -> object:
        return api(repo, path)

    def get_bytes(self, repo: str, path: str) -> bytes:
        result = subprocess.run(["gh", "api", f"repos/{repo}/{path}", "-H", "Accept: application/octet-stream"], capture_output=True)
        require(result.returncode == 0, f"GitHub asset read failed for {path}: {result.stderr.decode('utf-8', 'replace').strip()}")
        return result.stdout


def comparison_files(comparison: dict[str, object]) -> list[dict[str, object]]:
    require(isinstance(comparison, dict), "Invalid compare API response")
    files = comparison.get("files")
    require(isinstance(files, list), "Compare response files are missing")
    records: list[dict[str, object]] = []
    for value in files:
        require(isinstance(value, dict), "Invalid compare file entry")
        filename = value.get("filename")
        previous = value.get("previous_filename")
        status = value.get("status")
        blob_sha = value.get("sha")
        require(isinstance(filename, str) and safe_path(filename).as_posix() == filename, "Invalid compared filename")
        require(previous is None or isinstance(previous, str), "Invalid compared previous filename")
        require(isinstance(status, str) and bool(status), "Compared file status missing")
        require(isinstance(blob_sha, str) and HEX40.fullmatch(blob_sha) is not None, "Compared blob SHA missing")
        records.append({"filename": filename, "previous_filename": previous, "status": status, "sha": blob_sha})
    return sorted(records, key=lambda record: str(record["filename"]))


def complete_comparison(github: GhGitHubTransport, repo: str, baseline_sha: str, source_sha: str) -> dict[str, object]:
    first_path = f"compare/{baseline_sha}...{source_sha}?per_page=100"
    combined: dict[str, object] | None = None
    page = 1
    while True:
        path = first_path if page == 1 else f"{first_path}&page={page}"
        value = github.get(repo, path)
        require(isinstance(value, dict), "Invalid compare API response")
        files = value.get("files")
        commits = value.get("commits")
        require(isinstance(files, list) and isinstance(commits, list), "Compare files/commits are missing")
        require(len(files) <= 100 and len(commits) <= 100, "Invalid compare page size")
        if combined is None:
            combined = dict(value)
            combined["files"] = list(files)
            combined["commits"] = list(commits)
        else:
            require(value.get("status") == combined.get("status") and value.get("merge_base_commit") == combined.get("merge_base_commit"), "Compare identity changed between pages")
            combined["files"].extend(files)
            combined["commits"].extend(commits)
        if len(files) < 100 and len(commits) < 100:
            break
        page += 1
        require(page <= 100, "Compare pagination exceeds safety limit")
    assert combined is not None
    combined["complete"] = True
    return combined


def commit_tree(commit: dict[str, object], label: str) -> str:
    require(isinstance(commit, dict) and isinstance(commit.get("sha"), str) and HEX40.fullmatch(commit["sha"]) is not None, f"Invalid {label} commit")
    detail = commit.get("commit") or {}
    tree = detail.get("tree") if isinstance(detail, dict) else None
    require(isinstance(tree, dict) and isinstance(tree.get("sha"), str) and HEX40.fullmatch(tree["sha"]) is not None, f"Invalid {label} tree identity")
    return str(tree["sha"])


def evaluate_review(
    pull: dict[str, object],
    issue: dict[str, object],
    comment: dict[str, object],
    evidence: dict[str, object],
    evidence_body_sha256: str,
    source_sha: str,
    integration: dict[str, object],
    expected_reviewer: str,
    expected_acceptor: str,
    actor: str,
    dispatch_sha: str | None = None,
) -> dict[str, object]:
    require(HEX40.fullmatch(source_sha) is not None, "Invalid integrated source SHA")
    require(all(isinstance(value, dict) for value in (pull, issue, comment, evidence, integration)), "Invalid frozen review response")
    head = pull.get("head") or {}
    base = pull.get("base") or {}
    author = pull.get("user") or {}
    repo = integration.get("repo")
    require(isinstance(repo, str) and bool(repo), "Review repository missing")
    require(isinstance(head, dict) and isinstance(head.get("sha"), str) and HEX40.fullmatch(head["sha"]) is not None, "Review PR head missing")
    head_sha = str(head["sha"])
    head_repo = head.get("repo") or {}
    require(isinstance(head_repo, dict) and head_repo.get("full_name") == repo, "Review PR head repository mismatch")
    require(isinstance(base, dict) and base.get("ref") == "develop", "Review PR base must be develop")
    base_repo = base.get("repo") or {}
    require(isinstance(base_repo, dict) and base_repo.get("full_name") == repo, "Review PR base repository mismatch")
    require(pull.get("merged") is True and bool(pull.get("merged_at")), "Review PR is not merged")
    require(pull.get("merge_commit_sha") == source_sha, "RC source is not the integrated PR merge commit")
    require(isinstance(author, dict) and bool(author.get("login")), "Review PR author missing")
    if dispatch_sha is not None:
        require(HEX40.fullmatch(dispatch_sha) is not None and dispatch_sha == source_sha, "RC dispatch is not the exact integrated develop SHA")

    integrated_commit = integration.get("commit")
    baseline_commit = integration.get("baseline_commit")
    require(isinstance(integrated_commit, dict) and integrated_commit.get("sha") == source_sha, "Integrated commit identity mismatch")
    baseline_sha = integration.get("baseline_sha")
    require(isinstance(baseline_sha, str) and HEX40.fullmatch(baseline_sha) is not None, "Trusted Stable baseline SHA missing")
    require(isinstance(baseline_commit, dict) and baseline_commit.get("sha") == baseline_sha, "Stable baseline commit identity mismatch")
    parents = integrated_commit.get("parents")
    require(isinstance(parents, list) and parents, "Integrated commit parents missing")
    parent_shas: list[str] = []
    for parent in parents:
        require(isinstance(parent, dict) and isinstance(parent.get("sha"), str) and HEX40.fullmatch(parent["sha"]) is not None, "Invalid integrated commit parent")
        parent_shas.append(str(parent["sha"]))
    if len(parent_shas) == 2 and parent_shas[1] == head_sha and source_sha != head_sha:
        merge_method = "merge"
    elif len(parent_shas) == 1 and source_sha != head_sha:
        merge_method = "squash"
    else:
        raise ReleaseError("Unsupported merge identity; ordinary merge or squash required")

    comparison = integration.get("comparison")
    require(isinstance(comparison, dict) and comparison.get("complete") is True, "Complete frozen compare is required")
    require(comparison.get("status") == "ahead", "Frozen source must be ahead of the trusted Stable baseline")
    merge_base = comparison.get("merge_base_commit") or {}
    require(isinstance(merge_base, dict) and merge_base.get("sha") == baseline_sha, "Frozen compare does not start at trusted Stable baseline")
    files = comparison_files(comparison)
    require(bool(files), "Frozen release delta is empty")
    encoded_diff = json.dumps(files, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
    diff_sha256 = hashlib.sha256(encoded_diff).hexdigest()
    raw_commits = comparison.get("commits")
    require(isinstance(raw_commits, list) and bool(raw_commits), "Frozen compare commits are missing")
    commit_shas: list[str] = []
    authors: set[str] = {str(author["login"])}
    for value in raw_commits:
        require(isinstance(value, dict) and isinstance(value.get("sha"), str) and HEX40.fullmatch(value["sha"]) is not None, "Invalid frozen delta commit")
        commit_author = value.get("author") or {}
        require(isinstance(commit_author, dict) and bool(commit_author.get("login")), "Frozen delta commit author missing; independent review cannot be established")
        commit_shas.append(str(value["sha"]))
        authors.add(str(commit_author["login"]))
    require(len(commit_shas) == len(set(commit_shas)), "Duplicate commit across frozen compare pages")
    commit_shas.sort()
    source_tree_sha = commit_tree(integrated_commit, "integrated")
    baseline_tree_sha = commit_tree(baseline_commit, "baseline")

    require(evidence.get("schema") == REVIEW_SCHEMA, "Frozen review evidence schema mismatch")
    repeat = integration.get("repeat") is True
    expected_evidence = {
        "repo": repo,
        "cycle_id": integration.get("cycle_id"),
        "baseline_sha": baseline_sha,
        "baseline_release_id": integration.get("baseline_release_id"),
        "baseline_manifest_sha256": integration.get("baseline_manifest_sha256"),
        "baseline_tree_sha": baseline_tree_sha,
        "source_sha": source_sha,
        "source_tree_sha": source_tree_sha,
        "diff_sha256": diff_sha256,
        "commit_shas": commit_shas,
        "result": "APPROVED",
        "reviewer": expected_reviewer,
    }
    for key, expected in expected_evidence.items():
        if key == "baseline_manifest_sha256" and repeat:
            require(isinstance(evidence.get(key), str) and HEX64.fullmatch(evidence[key]) is not None, "Frozen review original baseline manifest SHA-256 missing")
            continue
        require(evidence.get(key) == expected, f"Frozen review evidence mismatch: {key}")
    require(isinstance(integration.get("cycle_id"), str) and bool(integration["cycle_id"]), "RC cycle ID missing")
    require(isinstance(evidence.get("reviewed_at"), str) and bool(evidence["reviewed_at"]), "Frozen review timestamp missing")
    require(bool(expected_reviewer) and bool(expected_acceptor) and bool(actor), "Protected reviewer/acceptor/actor identity missing")
    require(actor != expected_reviewer and actor != expected_acceptor, "Dispatch actor must differ from reviewer and physical acceptor")
    require(expected_reviewer not in authors and expected_acceptor not in authors, "Reviewer/acceptor authored a commit in the complete frozen delta")
    require(str(author["login"]) in authors, "Integrated PR author is outside the complete frozen delta")

    require(issue.get("locked") is True, "Frozen review issue must be locked")
    require(issue.get("repository_url") == f"https://api.github.com/repos/{repo}", "Frozen review issue repository mismatch")
    expected_issue_urls = {f"https://github.com/{repo}/issues/{issue.get('number')}", f"https://github.com/{repo}/pull/{issue.get('number')}"}
    require(issue.get("html_url") in expected_issue_urls, "Frozen review issue URL mismatch")
    require(comment.get("issue_url") == f"https://api.github.com/repos/{repo}/issues/{issue.get('number')}", "Frozen review comment repository mismatch")
    require(comment.get("html_url") == f"{issue['html_url']}#issuecomment-{comment.get('id')}", "Frozen review comment URL mismatch")
    require(comment.get("minimized") is not True, "Minimized frozen review is forbidden")
    require(comment.get("author_association") in TRUSTED_ASSOCIATIONS, "Frozen reviewer association is not trusted")
    reviewer = comment.get("user") or {}
    require(isinstance(reviewer, dict) and reviewer.get("login") == expected_reviewer, "Frozen review comment author mismatch")
    require(isinstance(comment.get("created_at"), str) and comment.get("created_at") == comment.get("updated_at"), "Frozen review comment was edited or has no immutable timestamp")
    body = comment.get("body")
    require(isinstance(body, str) and hashlib.sha256(body.encode("utf-8")).hexdigest() == evidence_body_sha256, "Frozen review comment body SHA-256 mismatch")
    try:
        body_evidence = json.loads(body)
    except json.JSONDecodeError as error:
        raise ReleaseError(f"Invalid frozen review JSON: {error}") from error
    require(body_evidence == evidence, "Frozen review evidence object mismatch")

    develop_sha = integration.get("develop_sha")
    develop_comparison = integration.get("develop_compare")
    require(isinstance(develop_sha, str) and HEX40.fullmatch(develop_sha) is not None, "Current develop SHA missing")
    require(isinstance(develop_comparison, dict), "Develop ancestry response missing")
    require(develop_comparison.get("status") in {"identical", "ahead"}, "RC source is not contained in current develop")
    develop_base = develop_comparison.get("merge_base_commit") or {}
    require(isinstance(develop_base, dict) and develop_base.get("sha") == source_sha, "Develop ancestry merge base mismatch")
    return {
        "status": "PASS",
        "gate": "review",
        "gates": ["review"],
        "schema": REVIEW_SCHEMA,
        "source_sha": source_sha,
        "source_tree_sha": source_tree_sha,
        "merge_commit_sha": source_sha,
        "merge_method": merge_method,
        "pr": pull.get("number"),
        "base": base.get("ref"),
        "head": head_sha,
        "author": author.get("login"),
        "authors": sorted(authors),
        "commits": commit_shas,
        "reviewer": expected_reviewer,
        "reviewer_association": comment.get("author_association"),
        "url": pull.get("html_url"),
        "review_url": comment.get("html_url"),
        "reviewed_at": evidence["reviewed_at"],
        "cycle_id": integration.get("cycle_id"),
        "baseline_sha": baseline_sha,
        "baseline_release_id": integration.get("baseline_release_id"),
        "baseline_manifest_sha256": evidence.get("baseline_manifest_sha256"),
        "baseline_tree_sha": baseline_tree_sha,
        "develop_sha": develop_sha,
        "dispatch_sha": dispatch_sha,
        "files": files,
        "diff_sha256": diff_sha256,
    }


def verify_review(args: argparse.Namespace, github: GhGitHubTransport) -> dict[str, object]:
    source_sha = args.source_sha.lower()
    baseline_sha = args.baseline_sha.lower()
    require(HEX40.fullmatch(source_sha) is not None and HEX40.fullmatch(baseline_sha) is not None, "Invalid integrated or baseline SHA")
    require(isinstance(args.pr, int) and args.pr > 0, "Invalid review PR")
    require(isinstance(args.review_issue, int) and args.review_issue > 0 and isinstance(args.review_comment_id, int) and args.review_comment_id > 0, "Invalid frozen review issue/comment")
    expected_body_sha = args.review_evidence_sha256.lower()
    require(HEX64.fullmatch(expected_body_sha) is not None, "Invalid frozen review body SHA-256")
    pull = github.get(args.repo, f"pulls/{args.pr}")
    require(isinstance(pull, dict) and pull.get("merge_commit_sha") == source_sha, "RC source is not the integrated PR merge commit")
    baseline_release = github.get(args.repo, f"releases/tags/{args.baseline_tag}")
    require(isinstance(baseline_release, dict) and baseline_release.get("id") == args.baseline_id, "Trusted Stable baseline release ID mismatch")
    require(baseline_release.get("tag_name") == args.baseline_tag and baseline_release.get("draft") is False and baseline_release.get("prerelease") is False, "Review baseline is not published Stable")
    expected_baseline_manifest_sha = args.baseline_manifest_sha256.lower()
    require(HEX64.fullmatch(expected_baseline_manifest_sha) is not None, "Invalid Stable baseline manifest SHA-256")
    assets = baseline_release.get("assets") or []
    require(isinstance(assets, list), "Stable baseline assets missing")
    matching_assets = [asset for asset in assets if isinstance(asset, dict) and asset.get("name") == args.baseline_manifest]
    require(len(matching_assets) == 1, "Stable baseline manifest asset is missing or ambiguous")
    asset = matching_assets[0]
    require(isinstance(asset.get("id"), int) and asset.get("digest") == f"sha256:{expected_baseline_manifest_sha}", "Stable baseline manifest asset identity/digest mismatch")
    content = github.get_bytes(args.repo, f"releases/assets/{asset['id']}")
    require(hashlib.sha256(content).hexdigest() == expected_baseline_manifest_sha, "Stable baseline manifest content SHA-256 mismatch")
    if isinstance(asset.get("size"), int):
        require(len(content) == asset["size"], "Stable baseline manifest asset size mismatch")
    baseline_target = baseline_release.get("target_commitish")
    repeat = False
    if args.baseline_manifest == "update.json":
        try:
            baseline_manifest = json.loads(content.decode("utf-8"))
        except (json.JSONDecodeError, UnicodeError) as error:
            raise ReleaseError("Invalid Stable baseline update.json") from error
        require(isinstance(baseline_manifest, dict) and isinstance(baseline_manifest.get("sourceSha"), str), "Stable baseline manifest sourceSha missing")
        manifest_source = baseline_manifest["sourceSha"].lower()
        repeat = manifest_source == source_sha and args.version == args.baseline_version
        require(manifest_source == baseline_sha or repeat, "Caller baseline SHA does not match trusted Stable manifest")
    else:
        repeat = baseline_target == source_sha and args.version == args.baseline_version
        require(baseline_target == baseline_sha or repeat, "Checksum baseline requires matching release target_commitish")
    integrated_commit = github.get(args.repo, f"commits/{source_sha}")
    baseline_commit = github.get(args.repo, f"commits/{baseline_sha}")
    require(isinstance(integrated_commit, dict) and isinstance(baseline_commit, dict), "Invalid frozen commit API response")
    comparison = complete_comparison(github, args.repo, baseline_sha, source_sha)
    develop_ref = github.get(args.repo, "git/refs/heads/develop")
    require(isinstance(develop_ref, dict) and develop_ref.get("ref") == "refs/heads/develop", "Develop ref response mismatch")
    develop_object = develop_ref.get("object") or {}
    require(isinstance(develop_object, dict) and develop_object.get("type") == "commit", "Develop ref is not a commit")
    develop_sha = develop_object.get("sha")
    require(isinstance(develop_sha, str) and HEX40.fullmatch(develop_sha) is not None, "Current develop SHA missing")
    develop_compare = github.get(args.repo, f"compare/{source_sha}...{develop_sha}?per_page=100")
    issue = github.get(args.repo, f"issues/{args.review_issue}")
    comment = github.get(args.repo, f"issues/comments/{args.review_comment_id}")
    require(isinstance(issue, dict) and issue.get("number") == args.review_issue, "Frozen review issue ID mismatch")
    require(isinstance(comment, dict) and comment.get("id") == args.review_comment_id, "Frozen review comment ID mismatch")
    body = comment.get("body")
    require(isinstance(body, str), "Frozen review comment body missing")
    actual_body_sha = hashlib.sha256(body.encode("utf-8")).hexdigest()
    require(actual_body_sha == expected_body_sha, "Frozen review comment body SHA-256 mismatch")
    try:
        evidence = json.loads(body)
    except json.JSONDecodeError as error:
        raise ReleaseError(f"Invalid frozen review JSON: {error}") from error
    require(isinstance(evidence, dict), "Frozen review evidence must be an object")
    integration = {
        "repo": args.repo,
        "cycle_id": args.cycle_id,
        "commit": integrated_commit,
        "baseline_commit": baseline_commit,
        "baseline_sha": baseline_sha,
        "baseline_release_id": args.baseline_id,
        "baseline_manifest_sha256": expected_baseline_manifest_sha,
        "repeat": repeat,
        "comparison": comparison,
        "develop_sha": develop_sha,
        "develop_compare": develop_compare,
    }
    return evaluate_review(pull, issue, comment, evidence, actual_body_sha, source_sha, integration, args.reviewer, args.physical_acceptor, args.actor, getattr(args, "dispatch_sha", None))


def evaluate_physical(
    evidence: dict[str, object],
    project: str,
    cycle_id: str,
    source_sha: str,
    manifest_sha256: str,
    primary_asset: str,
    payload: list[dict[str, object]],
    acceptor: str,
    review: dict[str, object],
) -> dict[str, object]:
    require(project in {"drmBuildManager", "drmLLMstudio"}, "Unknown physical evidence project")
    require(evidence.get("schema") == PHYSICAL_SCHEMA, "Physical evidence schema mismatch")
    require(evidence.get("project") == project and evidence.get("cycle_id") == cycle_id, "Physical evidence cycle mismatch")
    require(evidence.get("source_sha") == source_sha, "Physical evidence integrated SHA mismatch")
    require(HEX64.fullmatch(manifest_sha256) is not None and evidence.get("manifest_sha256") == manifest_sha256, "Physical evidence manifest SHA-256 mismatch")
    require(evidence.get("result") == "PASS" and evidence.get("windows10") is True, "Physical Windows 10 PASS required")
    require(evidence.get("windows_architecture") == "x64", "Physical Windows 10 x64 required")
    require(isinstance(review, dict) and review.get("status") == "PASS" and review.get("gate") == "review", "Independent review proof mismatch")
    require(review.get("source_sha") == source_sha and review.get("merge_commit_sha") == source_sha, "Review integrated SHA mismatch")
    require(isinstance(review.get("author"), str) and bool(review["author"]), "Review author missing")
    authors = review.get("authors")
    require(isinstance(authors, list) and review["author"] in authors, "Review commit authors missing")
    require(bool(acceptor) and evidence.get("acceptor") == acceptor, "Physical evidence acceptor mismatch")
    require(acceptor not in authors, "Self-acceptance is forbidden")
    require(isinstance(evidence.get("tested_at"), str) and bool(evidence["tested_at"]), "Physical evidence timestamp missing")
    expected = sorted(({"path": record["path"], "sha256": record["sha256"], "bytes": record["bytes"]} for record in payload), key=lambda record: str(record["path"]))
    require(any(record["path"] == primary_asset for record in expected), f"Primary asset missing from RC payload: {primary_asset}")
    artifacts = evidence.get("artifacts")
    require(isinstance(artifacts, list), "Physical evidence artifact inventory missing")
    actual: list[dict[str, object]] = []
    for record in artifacts:
        require(isinstance(record, dict), "Invalid physical evidence artifact")
        path = record.get("path")
        sha256 = record.get("sha256")
        size = record.get("bytes")
        require(isinstance(path, str) and safe_path(path).as_posix() == path, "Invalid physical evidence artifact path")
        require(isinstance(sha256, str) and HEX64.fullmatch(sha256) is not None, "Invalid physical evidence artifact SHA-256")
        require(isinstance(size, int) and size >= 0, "Invalid physical evidence artifact size")
        actual.append({"path": path, "sha256": sha256, "bytes": size})
    actual.sort(key=lambda record: str(record["path"]))
    require(actual == expected, "Physical evidence artifact inventory or SHA-256 mismatch")
    hardware: dict[str, object] = {"windows10": True, "windows_architecture": "x64"}
    if project == "drmLLMstudio":
        require(evidence.get("gpu") == "RX 7800 XT", "Studio physical RX 7800 XT required")
        vulkan = evidence.get("vulkan")
        require(isinstance(vulkan, dict), "Studio Vulkan evidence missing")
        require(vulkan.get("status") == "PASS" and vulkan.get("backend") == "vulkan" and vulkan.get("device") == "RX 7800 XT", "Studio RX 7800 XT Vulkan PASS required")
        hardware["gpu"] = evidence["gpu"]
        hardware["vulkan"] = dict(vulkan)
    return {
        "status": "PASS",
        "gate": "physical",
        "gates": ["physical"],
        "source_sha": source_sha,
        "cycle_id": cycle_id,
        "manifest_sha256": manifest_sha256,
        "artifacts": expected,
        "acceptor": acceptor,
        "tested_at": evidence["tested_at"],
        "hardware": hardware,
    }


def verify_physical(args: argparse.Namespace, github: GhGitHubTransport, review: dict[str, object], payload: list[dict[str, object]]) -> dict[str, object]:
    require(isinstance(args.physical_issue, int) and args.physical_issue > 0, "Invalid physical evidence issue")
    require(isinstance(args.physical_comment_id, int) and args.physical_comment_id > 0, "Invalid physical evidence comment ID")
    expected_body_sha = args.physical_evidence_sha256.lower()
    require(HEX64.fullmatch(expected_body_sha) is not None, "Invalid physical evidence body SHA-256")
    issue = github.get(args.repo, f"issues/{args.physical_issue}")
    comment = github.get(args.repo, f"issues/comments/{args.physical_comment_id}")
    require(isinstance(issue, dict) and isinstance(comment, dict), "Invalid physical evidence API response")
    require(issue.get("number") == args.physical_issue, "Physical evidence issue ID mismatch")
    require(issue.get("locked") is True, "Physical evidence issue must be locked")
    require(issue.get("repository_url") == f"https://api.github.com/repos/{args.repo}", "Physical evidence issue repository mismatch")
    expected_issue_urls = {
        f"https://github.com/{args.repo}/issues/{args.physical_issue}",
        f"https://github.com/{args.repo}/pull/{args.physical_issue}",
    }
    require(issue.get("html_url") in expected_issue_urls, "Physical evidence issue URL mismatch")
    require(comment.get("id") == args.physical_comment_id, "Physical evidence comment ID mismatch")
    require(comment.get("issue_url") == f"https://api.github.com/repos/{args.repo}/issues/{args.physical_issue}", "Physical evidence comment repository mismatch")
    require(comment.get("html_url") == f"{issue['html_url']}#issuecomment-{args.physical_comment_id}", "Physical evidence comment URL mismatch")
    require(comment.get("minimized") is not True, "Minimized physical evidence is forbidden")
    require(isinstance(comment.get("updated_at"), str) and bool(comment["updated_at"]), "Physical evidence comment timestamp missing")
    require(isinstance(comment.get("created_at"), str) and comment.get("created_at") == comment.get("updated_at"), "Physical evidence comment was edited or has no immutable timestamp")
    author = comment.get("user") or {}
    require(isinstance(author, dict) and author.get("login") == args.physical_acceptor, "Physical evidence author is not the authorized acceptor")
    require(comment.get("author_association") in TRUSTED_ASSOCIATIONS, "Physical evidence author association is not trusted")
    body = comment.get("body")
    require(isinstance(body, str), "Physical evidence comment body missing")
    actual_body_sha = hashlib.sha256(body.encode("utf-8")).hexdigest()
    require(actual_body_sha == expected_body_sha, "Physical evidence comment body SHA-256 mismatch")
    try:
        evidence = json.loads(body)
    except json.JSONDecodeError as error:
        raise ReleaseError(f"Invalid physical evidence JSON: {error}") from error
    require(isinstance(evidence, dict), "Invalid physical evidence JSON")
    proof = evaluate_physical(evidence, args.project, args.cycle_id, args.source_sha.lower(), args.manifest_sha256.lower(), args.primary_asset, payload, args.physical_acceptor, review)
    proof.update({
        "evidence_url": comment.get("html_url"),
        "source": {
            "type": "github_issue_comment",
            "repo": args.repo,
            "issue": args.physical_issue,
            "comment_id": args.physical_comment_id,
            "url": comment.get("html_url"),
            "body_sha256": actual_body_sha,
            "author": author.get("login"),
            "author_association": comment.get("author_association"),
            "updated_at": comment.get("updated_at"),
        },
    })
    return proof


def run_mutation(command: list[str], mutation: bool = False) -> None:
    result = subprocess.run(command, text=True, capture_output=True)
    if result.returncode == 0:
        return
    message = f"Publication command failed: {' '.join(command)}: {result.stderr.strip()}"
    if mutation:
        raise PublicationError(message)
    raise ReleaseError(message)


class GhReleaseTransport:
    def __init__(self, repo: str):
        self.repo = repo

    def get_release(self, tag: str) -> dict[str, object]:
        value = api(self.repo, f"releases/tags/{release_tag(tag)}")
        require(isinstance(value, dict), "Invalid release response")
        return value

    def get_release_optional(self, tag: str) -> dict[str, object] | None:
        try:
            return self.get_release(tag)
        except ReleaseError as error:
            if "HTTP 404" in str(error):
                return None
            raise

    def download_release(self, tag: str, directory: Path) -> None:
        run_mutation(["gh", "release", "download", release_tag(tag), "--repo", self.repo, "--dir", str(directory), "--pattern", "*"])

    def create_release(self, tag: str, source_sha: str, title: str, notes: str) -> dict[str, object]:
        run_mutation(["gh", "release", "create", release_tag(tag), "--repo", self.repo, "--draft", "--prerelease=false", "--latest=false", "--target", source_sha, "--title", title, "--notes", notes], mutation=True)
        return self.get_release(tag)

    def upload_asset(self, tag: str, release_id: int, path: Path, expected: dict[str, object] | None) -> dict[str, object]:
        current = self.get_release(tag)
        require_asset_cas(current, release_id, path.name, expected)
        command = ["gh", "release", "upload", release_tag(tag), str(path), "--repo", self.repo]
        if expected is not None:
            command.append("--clobber")
        run_mutation(command, mutation=True)
        return self.get_release(tag)

    def edit_release(self, tag: str, release_id: int, expected: dict[str, object], title: str, notes: str, draft: bool, prerelease: bool, latest: bool | None) -> dict[str, object]:
        current = self.get_release(tag)
        require(current.get("id") == release_id and same_release(current, expected), "Release CAS mismatch before edit")
        command = ["gh", "release", "edit", release_tag(tag), "--repo", self.repo, "--title", title, "--notes", notes, f"--draft={str(draft).lower()}", f"--prerelease={str(prerelease).lower()}"]
        if latest is not None:
            command.append("--latest" if latest else "--latest=false")
        run_mutation(command, mutation=True)
        return self.get_release(tag)

    def delete_release(self, tag: str, release_id: int, expected: dict[str, object]) -> None:
        current = self.get_release(tag)
        require(current.get("id") == release_id and same_release(current, expected), "Release CAS mismatch before delete")
        run_mutation(["gh", "release", "delete", release_tag(tag), "--repo", self.repo, "--yes"], mutation=True)


def download_payload(transport: GhReleaseTransport, tag: str, root: Path) -> list[dict[str, object]]:
    transport.download_release(tag, root)
    return inventory(root)


def publication_report(args: argparse.Namespace, status: str, target: dict[str, object] | None, rollback: str) -> dict[str, object]:
    return {
        "schema": "drm.protected-publication.v1",
        "status": status,
        "mode": args.mode,
        "project": args.project,
        "cycle_id": args.cycle_id,
        "source_sha": args.source_sha.lower(),
        "version": args.version,
        "target_tag": f"v{args.version}" if args.mode == "create" else args.baseline_tag,
        "target_id": target.get("id") if target else None,
        "candidate_manifest_sha256": args.manifest_sha256.lower(),
        "lock": PUBLICATION_LOCK,
        "gates": sorted(PUBLICATION_GATES),
        "zero_rebuild": True,
        "rollback": rollback,
    }


def release_metadata(release: dict[str, object]) -> dict[str, object]:
    return {key: release.get(key) for key in ("name", "body", "draft", "prerelease", "target_commitish")}


def publish_release(args: argparse.Namespace, transport: GhReleaseTransport, github: GhGitHubTransport | None = None) -> dict[str, object]:
    require(os.environ.get("DRM_PUBLICATION_LOCK") == PUBLICATION_LOCK, "Global publication lock required")
    github = github or GhGitHubTransport()
    source_sha = args.source_sha.lower()
    require(args.candidate_root.is_dir() and not args.candidate_root.is_symlink(), "Candidate root must be a regular directory")
    require(args.baseline_root.is_dir() and not args.baseline_root.is_symlink(), "Baseline root must be a regular directory")
    candidate_root = args.candidate_root.resolve()
    manifest = verify_manifest(candidate_root, args.manifest_sha256.lower(), args.project, args.cycle_id, source_sha, args.version)
    payload = manifest["payload"]
    require(isinstance(payload, list) and payload, "RC payload missing")
    review = verify_review(args, github)
    physical = verify_physical(args, github, review, payload)
    write_json(args.review_proof_output, review)
    write_json(args.physical_proof_output, physical)
    before = read_json(args.baseline_before)
    after = read_json(args.baseline_after)
    require(isinstance(before, dict) and same_release(before, after), "Stable baseline changed during preflight")
    require(before.get("id") == args.baseline_id and before.get("draft") is False and before.get("prerelease") is False, "Stable baseline identity mismatch")
    require(before.get("tag_name") == args.baseline_tag, "Stable baseline tag mismatch")
    baseline_target = before.get("target_commitish")
    repeat = args.version == args.baseline_version and baseline_target in {args.baseline_sha, args.source_sha}
    require(args.baseline_manifest == "update.json" or baseline_target == args.baseline_sha or baseline_target == args.source_sha and args.version == args.baseline_version, "Stable baseline commit does not match the reviewed trusted baseline")
    baseline = args.baseline_root.resolve()
    baseline_manifest = inside(baseline, args.baseline_manifest)
    require(digest(baseline_manifest) == args.baseline_manifest_sha256.lower(), "Stable baseline manifest SHA-256 mismatch")
    baseline_records = inventory(baseline)
    baseline_manifest_value = verify_baseline_manifest(baseline_manifest, args.baseline_tag, args.baseline_version, baseline_records, args.primary_asset)
    if isinstance(baseline_manifest_value, dict) and "sourceSha" in baseline_manifest_value:
        manifest_source = baseline_manifest_value.get("sourceSha")
        require(manifest_source == args.baseline_sha or repeat and manifest_source == args.source_sha, "Stable baseline manifest source does not match the reviewed baseline")
    require(review.get("baseline_sha") == args.baseline_sha and review.get("cycle_id") == args.cycle_id, "Review proof baseline/cycle mismatch")
    require(version_tuple(args.version) >= version_tuple(args.baseline_version), "Stable downgrade forbidden")
    current_baseline = transport.get_release(args.baseline_tag)
    require(same_release(current_baseline, before), "Stable baseline CAS mismatch")
    title = f"{args.project} Stable v{args.version}"
    notes = f"Accepted source: {source_sha}. Zero rebuild. RC: {args.cycle_id}."
    target_tag = f"v{args.version}" if args.mode == "create" else args.baseline_tag
    target = transport.get_release_optional(target_tag)
    if args.mode == "create" and target is not None:
        require(target.get("target_commitish") == source_sha and target.get("name") == title and target.get("body") == notes, "Target release already exists with different identity")
        require(target.get("draft") is False and target.get("prerelease") is False, "Target release is not published")
        with tempfile.TemporaryDirectory(prefix="drm-published-readback-") as temporary:
            require(download_payload(transport, target_tag, Path(temporary)) == payload, "Existing target payload mismatch")
        require_release_payload(target, payload)
        report = publication_report(args, "ALREADY_PUBLISHED", target, "NOT_TRIGGERED")
        write_json(args.output, report)
        return report
    if args.mode == "update":
        require(target is not None and target.get("id") == args.baseline_id, "Stable update target mismatch")
        if args.baseline_version == args.version:
            require(target.get("name") == title and target.get("body") == notes, "Target version already exists with different metadata")
            require(isinstance(baseline_manifest_value, dict) and baseline_manifest_value.get("sourceSha") == source_sha and baseline_records == payload, "Same-version repeat requires matching JSON source identity and content")
            require_release_payload(target, payload)
            report = publication_report(args, "ALREADY_PUBLISHED", target, "NOT_TRIGGERED")
            write_json(args.output, report)
            return report
        baseline_assets = before.get("assets") or []
        require(isinstance(baseline_assets, list) and {asset.get("name") for asset in baseline_assets if isinstance(asset, dict)} == {record["path"] for record in payload}, "Stable asset replacement set mismatch")
    else:
        require(target is None, "Target Stable tag already exists")
        require(version_tuple(args.version) > version_tuple(args.baseline_version), "New Stable version must advance baseline")
    mutation_started = False
    try:
        if args.mode == "create":
            require(transport.get_release_optional(target_tag) is None, "Target tag appeared before publication")
            target = transport.create_release(target_tag, source_sha, title, notes)
            mutation_started = True
            for record in payload:
                name = str(record["path"])
                target = transport.upload_asset(target_tag, int(target["id"]), inside(candidate_root, name), None)
                mutation_started = True
            require_release_payload(target, payload)
            target = transport.edit_release(target_tag, int(target["id"]), target, title, notes, False, False, True)
            mutation_started = True
        else:
            target = transport.get_release(target_tag)
            require(same_release(target, before), "Stable CAS changed before first asset mutation")
            for record in payload:
                name = str(record["path"])
                expected = release_asset(target, name)
                target = transport.upload_asset(target_tag, int(target["id"]), inside(candidate_root, name), expected)
                mutation_started = True
            require_release_payload(target, payload)
            target = transport.edit_release(target_tag, int(target["id"]), target, title, notes, False, False, True)
            mutation_started = True
        require(target.get("draft") is False and target.get("prerelease") is False, "Published release state mismatch")
        require_release_payload(target, payload)
        with tempfile.TemporaryDirectory(prefix="drm-published-readback-") as temporary:
            require(download_payload(transport, target_tag, Path(temporary)) == payload, "Published payload readback mismatch")
    except Exception as error:
        mutation_started = mutation_started or getattr(error, "mutation_started", False)
        if not mutation_started:
            raise
        try:
            if args.mode == "create":
                existing = transport.get_release_optional(target_tag)
                if existing is not None:
                    require(existing.get("target_commitish") == source_sha and existing.get("name") == title and existing.get("body") == notes, "Refusing to delete another release transaction")
                    require(isinstance(existing.get("draft"), bool) and existing.get("prerelease") is False, "Refusing to delete an unexpected release state")
                    candidate_records = {str(record["path"]): record for record in payload}
                    assets = existing.get("assets") or []
                    require(isinstance(assets, list) and len(assets) <= len(candidate_records), "Refusing to delete a foreign asset inventory")
                    for asset in assets:
                        require(isinstance(asset, dict) and asset.get("name") in candidate_records, "Refusing to delete a foreign release asset")
                        name = str(asset["name"])
                        record = candidate_records[name]
                        current_asset = release_asset(existing, name)
                        require(current_asset is not None and current_asset["digest"] == f"sha256:{record['sha256']}" and current_asset["bytes"] == record["bytes"], "Refusing to delete a concurrently changed asset")
                    transport.delete_release(target_tag, int(existing["id"]), existing)
                    baseline_now = transport.get_release(args.baseline_tag)
                    require(same_release(baseline_now, before), "Refusing to roll back a concurrent baseline change")
                    transport.edit_release(args.baseline_tag, int(baseline_now["id"]), baseline_now, str(before.get("name") or ""), str(before.get("body") or ""), bool(before.get("draft")), bool(before.get("prerelease")), True)
                require(transport.get_release_optional(target_tag) is None, "Target rollback delete failed")
            else:
                target = transport.get_release(target_tag)
                baseline_metadata = release_metadata(before)
                own_metadata = {"name": title, "body": notes, "draft": False, "prerelease": False, "target_commitish": before.get("target_commitish")}
                require(release_metadata(target) in (baseline_metadata, own_metadata), "Refusing to roll back concurrent release metadata")
                for record in baseline_records:
                    name = str(record["path"])
                    candidate_record = next(item for item in payload if item["path"] == name)
                    expected = release_asset(target, name)
                    allowed_digests = {f"sha256:{record['sha256']}", f"sha256:{candidate_record['sha256']}"}
                    require(expected is not None and expected["digest"] in allowed_digests, "Refusing to roll back a concurrent asset change")
                    target = transport.upload_asset(target_tag, int(target["id"]), inside(baseline, name), expected)
                target = transport.edit_release(target_tag, int(target["id"]), target, str(before.get("name") or ""), str(before.get("body") or ""), bool(before.get("draft")), bool(before.get("prerelease")), True)
            with tempfile.TemporaryDirectory(prefix="drm-rollback-readback-") as temporary:
                require(download_payload(transport, args.baseline_tag, Path(temporary)) == baseline_records, "Rollback baseline readback mismatch")
        except Exception as rollback_error:
            report = publication_report(args, "ROLLBACK_FAILED", target, "FAIL")
            write_json(args.output, report)
            raise ReleaseError(f"Publication failed and rollback failed: {error}; {rollback_error}") from rollback_error
        report = publication_report(args, "ROLLED_BACK", target, "PASS")
        write_json(args.output, report)
        raise ReleaseError(f"Publication failed; rollback PASS: {error}") from error
    report = publication_report(args, "PUBLISHED", target, "NOT_TRIGGERED")
    write_json(args.output, report)
    return report


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    smart = sub.add_parser("smart-fast")
    smart.add_argument("--base", required=True)
    smart.add_argument("--head", required=True)
    smart.add_argument("--root", type=Path, default=Path.cwd())
    smart.add_argument("--execute", action="store_true")
    smart.add_argument("--output", type=Path)
    dev = sub.add_parser("dev-check")
    dev.add_argument("--base", required=True)
    dev.add_argument("--head", required=True)
    dev.add_argument("--root", type=Path, default=Path.cwd())
    dev.add_argument("--output", type=Path)
    auth = sub.add_parser("authorize")
    auth.add_argument("--actor", required=True)
    auth.add_argument("--owner", required=True)
    auth.add_argument("--ref", required=True)
    auth.add_argument("--release-command", required=True)
    auth.add_argument("--stage", choices=["rc", "stable"], required=True)
    run = sub.add_parser("verify-run")
    run.add_argument("--repo", required=True)
    run.add_argument("--run-id", type=int, required=True)
    run.add_argument("--workflow", required=True)
    run.add_argument("--source-sha", required=True)
    run.add_argument("--owner", required=True)
    run.add_argument("--job", required=True)
    run.add_argument("--step", action="append", required=True)
    run.add_argument("--gate", action="append", required=True)
    run.add_argument("--artifact", action="append", default=[])
    run.add_argument("--expected-artifact-digest", action="append", default=[])
    run.add_argument("--output", type=Path, required=True)
    review = sub.add_parser("verify-review")
    review.add_argument("--repo", required=True)
    review.add_argument("--pr", type=int, required=True)
    review.add_argument("--reviewer", required=True)
    review.add_argument("--physical-acceptor", required=True)
    review.add_argument("--actor", required=True)
    review.add_argument("--source-sha", required=True)
    review.add_argument("--baseline-sha", required=True)
    review.add_argument("--baseline-tag", required=True)
    review.add_argument("--baseline-id", type=int, required=True)
    review.add_argument("--baseline-manifest", required=True)
    review.add_argument("--baseline-manifest-sha256", required=True)
    review.add_argument("--cycle-id", required=True)
    review.add_argument("--review-issue", type=int, required=True)
    review.add_argument("--review-comment-id", type=int, required=True)
    review.add_argument("--review-evidence-sha256", required=True)
    review.add_argument("--dispatch-sha")
    review.add_argument("--output", type=Path, required=True)
    manifest = sub.add_parser("manifest")
    manifest.add_argument("--root", type=Path, required=True)
    manifest.add_argument("--project", required=True)
    manifest.add_argument("--cycle-id", required=True)
    manifest.add_argument("--source-sha", required=True)
    manifest.add_argument("--tree-sha", required=True)
    manifest.add_argument("--version", required=True)
    manifest.add_argument("--recipe", required=True)
    manifest.add_argument("--recipe-sha", required=True)
    manifest.add_argument("--environment-recipe", required=True)
    manifest.add_argument("--environment-recipe-sha", required=True)
    manifest.add_argument("--proof", action="append", required=True)
    plan = sub.add_parser("plan")
    plan.add_argument("--candidate-root", type=Path, required=True)
    plan.add_argument("--project", required=True)
    plan.add_argument("--cycle-id", required=True)
    plan.add_argument("--source-sha", required=True)
    plan.add_argument("--version", required=True)
    plan.add_argument("--manifest-sha256", required=True)
    plan.add_argument("--baseline-root", type=Path, required=True)
    plan.add_argument("--baseline-before", type=Path, required=True)
    plan.add_argument("--baseline-after", type=Path, required=True)
    plan.add_argument("--baseline-id", type=int, required=True)
    plan.add_argument("--baseline-tag", required=True)
    plan.add_argument("--baseline-version", required=True)
    plan.add_argument("--baseline-manifest", required=True)
    plan.add_argument("--baseline-manifest-sha256", required=True)
    plan.add_argument("--output", type=Path, required=True)
    publish = sub.add_parser("publish")
    publish.add_argument("--repo", required=True)
    publish.add_argument("--owner", required=True)
    publish.add_argument("--mode", choices=["create", "update"], required=True)
    publish.add_argument("--candidate-root", type=Path, required=True)
    publish.add_argument("--project", required=True)
    publish.add_argument("--cycle-id", required=True)
    publish.add_argument("--source-sha", required=True)
    publish.add_argument("--version", required=True)
    publish.add_argument("--manifest-sha256", required=True)
    publish.add_argument("--primary-asset", required=True)
    publish.add_argument("--pr", type=int, required=True)
    publish.add_argument("--reviewer", required=True)
    publish.add_argument("--actor", required=True)
    publish.add_argument("--baseline-sha", required=True)
    publish.add_argument("--review-issue", type=int, required=True)
    publish.add_argument("--review-comment-id", type=int, required=True)
    publish.add_argument("--review-evidence-sha256", required=True)
    publish.add_argument("--physical-issue", type=int, required=True)
    publish.add_argument("--physical-comment-id", type=int, required=True)
    publish.add_argument("--physical-evidence-sha256", required=True)
    publish.add_argument("--physical-acceptor", required=True)
    publish.add_argument("--physical-proof-output", type=Path, required=True)
    publish.add_argument("--review-proof-output", type=Path, required=True)
    publish.add_argument("--baseline-root", type=Path, required=True)
    publish.add_argument("--baseline-before", type=Path, required=True)
    publish.add_argument("--baseline-after", type=Path, required=True)
    publish.add_argument("--baseline-id", type=int, required=True)
    publish.add_argument("--baseline-tag", required=True)
    publish.add_argument("--baseline-version", required=True)
    publish.add_argument("--baseline-manifest", required=True)
    publish.add_argument("--baseline-manifest-sha256", required=True)
    publish.add_argument("--output", type=Path, required=True)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "dev-check":
            report = dev_check(args.base, args.head, args.root.resolve())
            if args.output:
                write_json(args.output, report)
            print(json.dumps(report, ensure_ascii=False, sort_keys=True))
        elif args.command == "smart-fast":
            root = args.root.resolve()
            report = dev_check(args.base, args.head, root)
            paths = report["rust_changed_files"]
            filters = []
            if paths:
                mapping = {"portable-next/src/app_update.rs": "app_update::tests",
                           "portable-next/src/dev_mode.rs": "dev_mode::tests"}
                filters = sorted({mapping[p] for p in paths if p in mapping})
                if any(p not in mapping for p in paths):
                    filters = [""]
            commands = [["cargo", "test", "--locked", "--profile", "live-dev",
                         "--manifest-path", "portable-next/Cargo.toml"] + ([f] if f else [])
                        for f in filters]
            report["native_commands"] = commands
            report["native_status"] = "NOT_RUN" if commands else "NOT_REQUIRED"
            if args.execute and commands:
                require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() ==
                        subprocess.check_output(["git", "rev-parse", args.head], cwd=root, text=True).strip(),
                        "Smart Fast requires checked-out HEAD")
                require(not subprocess.check_output(["git", "status", "--porcelain"], cwd=root, text=True).strip(),
                        "Smart Fast requires clean working tree")
                for command in commands:
                    result = subprocess.run(command, cwd=root)
                    if result.returncode:
                        report["native_status"] = "FAIL"
                        report["status"] = "FAIL"
                        break
                else:
                    report["native_status"] = "PASS"
            if args.output:
                write_json(args.output, report)
            print(json.dumps(report, ensure_ascii=False, sort_keys=True))
            if report["native_status"] == "FAIL":
                return 1
        elif args.command == "authorize":
            authorize(args.actor, args.owner, args.ref, args.release_command, args.stage)
            print("AUTHORIZATION_PASS")
        elif args.command == "verify-run":
            proof = verify_run(args)
            write_json(args.output, proof)
            print(json.dumps({"status": "PASS", "run": proof["run"], "gates": proof["gates"]}, ensure_ascii=False, sort_keys=True))
        elif args.command == "verify-review":
            proof = verify_review(args, GhGitHubTransport())
            write_json(args.output, proof)
            print(json.dumps(proof, ensure_ascii=False, sort_keys=True))
        elif args.command == "publish":
            report = publish_release(args, GhReleaseTransport(args.repo), GhGitHubTransport())
            print(json.dumps(report, ensure_ascii=False, sort_keys=True))
        elif args.command == "manifest":
            print(json.dumps(create_manifest(args), ensure_ascii=False, sort_keys=True))
        elif args.command == "plan":
            plan = create_plan(args)
            print(json.dumps({"status": plan["status"], "publication": plan["publication"], "rollback": plan["rollback"]}, ensure_ascii=False, sort_keys=True))
        return 0
    except (ReleaseError, OSError, subprocess.SubprocessError) as error:
        print(f"FAIL {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
