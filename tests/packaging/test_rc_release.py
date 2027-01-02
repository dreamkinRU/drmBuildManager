from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("rc_release", ROOT / "tools" / "release" / "rc_release.py")
assert SPEC and SPEC.loader
rc = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rc)

REPO = "dreamkinRU/drmBuildManager"
OWNER = "dreamkinRU"
SOURCE = "a" * 40
DISPATCH = "b" * 40
TREE = "c" * 40
RECIPE = "d" * 40
ENVIRONMENT = "e" * 40
DIGEST = "sha256:" + "1" * 64


def write_json(path: Path, value: object) -> None:
    path.write_text(json.dumps(value), encoding="utf-8")


def proof(source: str, gates: list[str]) -> dict[str, object]:
    return {
        "status": "PASS",
        "source_sha": source,
        "gates": gates,
        "run": {"id": 10, "attempt": 1, "workflow": "production"},
        "jobs": [],
        "artifacts": [],
    }


def manifest_args(root: Path, proofs: list[Path], version: str = "0.2.0") -> argparse.Namespace:
    return argparse.Namespace(
        root=root,
        project="drmBuildManager",
        cycle_id="cycle-1",
        source_sha=SOURCE,
        tree_sha=TREE,
        version=version,
        recipe=".github/workflows/studio-production.yml",
        recipe_sha=RECIPE,
        environment_recipe=".github/actions/dbm-cache/action.yml",
        environment_recipe_sha=ENVIRONMENT,
        proof=[str(path) for path in proofs],
    )


def plan_args(candidate: Path, baseline: Path, before: Path, after: Path, output: Path, manifest_sha: str, baseline_sha: str, baseline_version: str = "0.1.0") -> argparse.Namespace:
    return argparse.Namespace(
        candidate_root=candidate,
        project="drmBuildManager",
        cycle_id="cycle-1",
        source_sha=SOURCE,
        version="0.2.0",
        manifest_sha256=manifest_sha,
        baseline_root=baseline,
        baseline_before=before,
        baseline_after=after,
        baseline_id=99,
        baseline_tag="latest",
        baseline_version=baseline_version,
        baseline_manifest="update.json",
        baseline_manifest_sha256=baseline_sha,
        output=output,
    )


class RouteTests(unittest.TestCase):
    def test_changed_scope_routes(self):
        self.assertEqual(rc.classify_paths(["docs/DEV_RC_STABLE.md"])["route"], "docs")
        self.assertEqual(rc.classify_paths([".github/workflows/rc-candidate.yml", "tools/release/rc_release.py"])["route"], "ci")
        self.assertEqual(rc.classify_paths(["portable-next/src/app.rs"])["route"], "product")
        mixed = rc.classify_paths(["docs/DEV_RC_STABLE.md", "portable-next/src/app.rs"])
        self.assertEqual(mixed["route"], "mixed")
        self.assertTrue(mixed["heavy_required"])

    def test_dev_rust_verification_scope_is_reported(self):
        # The cheap DEV checker must explicitly distinguish Rust product
        # changes from files it actually executes as regression tests.
        import inspect
        source = inspect.getsource(rc.dev_check)
        self.assertIn('report["rust_changed_files"]', source)
        self.assertIn('report["rust_verification"]', source)
        self.assertIn('"REQUIRED" if rust_paths or ".github/workflows/dev-candidate.yml" in paths else "NOT_REQUIRED"', source)
        self.assertIn('p.startswith("portable-next/")', source)
        self.assertIn('p.endswith(".rs")', source)
        self.assertIn('{"Cargo.toml", "Cargo.lock"}', source)

    def test_owner_command_and_stage_are_exact(self):
        rc.authorize(OWNER, OWNER, "refs/heads/develop", rc.RELEASE_COMMAND, "rc")
        rc.authorize(OWNER, OWNER, "refs/heads/develop", rc.RELEASE_COMMAND, "stable")
        for actor, ref, command, stage in (
            ("other", "refs/heads/develop", rc.RELEASE_COMMAND, "rc"),
            (OWNER, "refs/heads/feature/dev-rc", rc.RELEASE_COMMAND, "rc"),
            (OWNER, "refs/heads/main", rc.RELEASE_COMMAND, "rc"),
            (OWNER, "refs/heads/main", rc.RELEASE_COMMAND, "stable"),
            (OWNER, "refs/heads/develop", "ready", "rc"),
        ):
            with self.subTest(actor=actor, ref=ref, command=command, stage=stage), self.assertRaises(rc.ReleaseError):
                rc.authorize(actor, OWNER, ref, command, stage)

    def test_unsafe_paths_are_rejected(self):
        for value in ("../outside", "/absolute", "C:/outside", "dir\\outside"):
            with self.subTest(value=value), self.assertRaises(rc.ReleaseError):
                rc.safe_path(value)


class SmartFastTests(unittest.TestCase):
    def run_smart(self, paths, execute=False, dirty=False, failure=0):
        from unittest.mock import patch
        from contextlib import redirect_stdout, redirect_stderr
        from io import StringIO
        out = StringIO()
        with patch.object(rc, "dev_check", return_value={"rust_changed_files": paths, "status": "PASS"}), \
             patch.object(rc.subprocess, "check_output", side_effect=[SOURCE, SOURCE, "dirty" if dirty else ""]), \
             patch.object(rc.subprocess, "run") as run, redirect_stdout(out), redirect_stderr(StringIO()):
            run.return_value.returncode = failure
            args = ["smart-fast", "--base", TREE, "--head", SOURCE]
            if execute:
                args.append("--execute")
            status = rc.main(args)
            return status, json.loads(out.getvalue()) if out.getvalue() else None, run.call_count

    def test_plan_never_compiles(self):
        status, report, calls = self.run_smart(["portable-next/src/app_update.rs"])
        self.assertEqual((status, calls), (0, 0))
        self.assertEqual(report["native_status"], "NOT_RUN")
        self.assertEqual(report["native_commands"][0][-1], "app_update::tests")

    def test_unknown_scope_requires_full_explicit_test(self):
        _, report, calls = self.run_smart(["portable-next/Cargo.lock"])
        self.assertEqual(calls, 0)
        self.assertEqual(report["native_commands"][0][-1], "portable-next/Cargo.toml")

    def test_dirty_checkout_rejects_execution(self):
        status, _, calls = self.run_smart(["portable-next/src/dev_mode.rs"], execute=True, dirty=True)
        self.assertEqual((status, calls), (1, 0))

    def test_native_failure_is_not_pass(self):
        status, report, calls = self.run_smart(["portable-next/src/dev_mode.rs"], execute=True, failure=1)
        self.assertEqual((status, calls), (1, 1))
        self.assertEqual(report["native_status"], "FAIL")

    def test_no_rust_does_not_compile(self):
        status, report, calls = self.run_smart([], execute=True)
        self.assertEqual((status, calls), (0, 0))
        self.assertEqual(report["native_status"], "NOT_REQUIRED")


class ProvenanceTests(unittest.TestCase):
    def setUp(self):
        self.run = {
            "id": 11,
            "run_attempt": 1,
            "html_url": "https://example.invalid/run/11",
            "status": "completed",
            "conclusion": "success",
            "event": "workflow_dispatch",
            "head_sha": SOURCE,
            "path": ".github/workflows/portable-next.yml@main",
            "head_repository": {"full_name": REPO},
            "actor": {"login": OWNER},
            "triggering_actor": {"login": OWNER},
            "head_branch": "develop",
        }
        self.jobs = [{
            "id": 21,
            "name": "fast",
            "conclusion": "success",
            "labels": ["windows-latest"],
            "runner_name": "runner-1",
            "steps": [{"name": "Workspace tests", "conclusion": "success", "number": 4}],
        }]
        self.artifacts = [{
            "id": 31,
            "name": "builder-preview-update-" + SOURCE,
            "expired": False,
            "size_in_bytes": 10,
            "digest": DIGEST,
            "workflow_run": {"id": 11, "head_sha": SOURCE},
        }]

    def evaluate(self, expected_digests: list[str] | None = None):
        return rc.evaluate_run(
            self.run,
            self.jobs,
            self.artifacts,
            ".github/workflows/portable-next.yml",
            SOURCE,
            OWNER,
            REPO,
            "fast",
            ["Workspace tests"],
            ["fast", "native"],
            [(31, "builder-preview-update-" + SOURCE)],
            expected_digests or [],
        )

    def test_exact_manual_run_and_artifact_pass(self):
        result = self.evaluate([DIGEST])
        self.assertEqual(result["status"], "PASS")
        self.assertEqual(result["artifacts"][0]["digest"], DIGEST)

    def test_wrong_sha_event_actor_step_and_digest_fail_closed(self):
        for field, invalid in [("triggering_actor", {"login": "other"}), ("head_branch", "feature/stale")]:
            saved = self.run[field]
            self.run[field] = invalid
            with self.assertRaises(rc.ReleaseError):
                self.evaluate()
            self.run[field] = saved
        self.run["head_sha"] = DISPATCH
        with self.assertRaises(rc.ReleaseError):
            self.evaluate()
        self.run["head_sha"] = SOURCE
        self.run["event"] = "push"
        with self.assertRaises(rc.ReleaseError):
            self.evaluate()
        self.run["event"] = "workflow_dispatch"
        self.jobs[0]["steps"][0]["conclusion"] = "skipped"
        with self.assertRaises(rc.ReleaseError):
            self.evaluate()
        self.jobs[0]["steps"][0]["conclusion"] = "success"
        with self.assertRaises(rc.ReleaseError):
            self.evaluate(["sha256:" + "2" * 64])

    def test_every_matching_matrix_job_must_pass(self):
        self.jobs.append({
            "id": 22,
            "name": "fast (secondary)",
            "conclusion": "skipped",
            "steps": [{"name": "Workspace tests", "conclusion": "success", "number": 4}],
        })
        with self.assertRaises(rc.ReleaseError):
            self.evaluate()


class ManifestTests(unittest.TestCase):
    def make_candidate(self, root: Path, version: str = "0.2.0") -> str:
        payload = root / "candidate"
        payload.mkdir()
        (payload / "drmbuildmanager.exe").write_bytes(b"candidate-exe")
        write_json(payload / "update.json", {"version": version, "sourceSha": SOURCE})
        fast = root / "fast.json"
        production = root / "production.json"
        review = root / "review.json"
        write_json(fast, proof(SOURCE, ["fast", "native"]))
        write_json(production, proof(SOURCE, ["production", "profile"]))
        write_json(review, proof(SOURCE, ["review"]))
        result = rc.create_manifest(manifest_args(payload, [fast, production, review], version))
        return result["manifest_sha256"]

    def test_manifest_roundtrip_and_tamper_detection(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest_sha = self.make_candidate(root)
            candidate = root / "candidate"
            manifest = rc.verify_manifest(candidate, manifest_sha, "drmBuildManager", "cycle-1", SOURCE, "0.2.0")
            self.assertEqual(manifest["channel"], "RC")
            self.assertEqual(manifest["compilation"], "EXACTLY_ONCE_IN_PRODUCTION")
            (candidate / "drmbuildmanager.exe").write_bytes(b"tampered")
            with self.assertRaises(rc.ReleaseError):
                rc.verify_manifest(candidate, manifest_sha, "drmBuildManager", "cycle-1", SOURCE, "0.2.0")

    def test_extra_file_and_missing_gate_are_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest_sha = self.make_candidate(root)
            candidate = root / "candidate"
            (candidate / "extra.dll").write_bytes(b"extra")
            with self.assertRaises(rc.ReleaseError):
                rc.verify_manifest(candidate, manifest_sha, "drmBuildManager", "cycle-1", SOURCE, "0.2.0")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            payload = root / "candidate"
            payload.mkdir()
            (payload / "app.exe").write_bytes(b"app")
            incomplete = root / "incomplete.json"
            write_json(incomplete, proof(SOURCE, ["fast"]))
            with self.assertRaises(rc.ReleaseError):
                rc.create_manifest(manifest_args(payload, [incomplete]))

    def test_symlink_artifact_root_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            payload = root / "payload"
            payload.mkdir()
            (payload / "app.exe").write_bytes(b"app")
            link = root / "link"
            link.symlink_to(payload, target_is_directory=True)
            fast = root / "fast.json"
            production = root / "production.json"
            write_json(fast, proof(SOURCE, ["fast", "native"]))
            write_json(production, proof(SOURCE, ["production", "profile"]))
            with self.assertRaises(rc.ReleaseError):
                rc.create_manifest(manifest_args(link, [fast, production]))

    def test_stable_plan_preserves_hashes_and_rolls_back_without_network(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest_sha = self.make_candidate(root)
            baseline = root / "baseline"
            baseline.mkdir()
            (baseline / "drmbuildmanager.exe").write_bytes(b"baseline-exe")
            write_json(baseline / "update.json", {"version": "0.1.0"})
            baseline_sha = rc.digest(baseline / "update.json")
            metadata = {"id": 99, "draft": False, "prerelease": False, "tag_name": "latest"}
            before = root / "before.json"
            after = root / "after.json"
            write_json(before, metadata)
            write_json(after, metadata)
            output = root / "plan.json"
            plan = rc.create_plan(plan_args(root / "candidate", baseline, before, after, output, manifest_sha, baseline_sha))
            self.assertEqual(plan["status"], "DRY_RUN_PASS")
            self.assertTrue(plan["zero_rebuild"])
            self.assertTrue(plan["same_sha256"])
            self.assertEqual(plan["network_writes"], 0)
            self.assertEqual(plan["publication"], "NOT_RUN_DRY_RUN_ONLY")
            self.assertEqual(plan["rollback"]["status"], "PASS")
            candidate_hash = hashlib.sha256((root / "candidate" / "drmbuildmanager.exe").read_bytes()).hexdigest()
            self.assertEqual(plan["candidate_sha256"]["drmbuildmanager.exe"], candidate_hash)
            write_json(after, dict(metadata, id=100))
            with self.assertRaises(rc.ReleaseError):
                rc.create_plan(plan_args(root / "candidate", baseline, before, after, output, manifest_sha, baseline_sha))

    def test_stable_downgrade_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest_sha = self.make_candidate(root)
            baseline = root / "baseline"
            baseline.mkdir()
            (baseline / "drmbuildmanager.exe").write_bytes(b"baseline-exe")
            write_json(baseline / "update.json", {"version": "0.3.0"})
            baseline_sha = rc.digest(baseline / "update.json")
            metadata = {"id": 99, "draft": False, "prerelease": False, "tag_name": "latest"}
            before = root / "before.json"
            after = root / "after.json"
            write_json(before, metadata)
            write_json(after, metadata)
            with self.assertRaises(rc.ReleaseError):
                rc.create_plan(plan_args(root / "candidate", baseline, before, after, root / "plan.json", manifest_sha, baseline_sha, "0.3.0"))


class WorkflowTests(unittest.TestCase):
    def test_baseline_cas_ignores_only_asset_download_counters(self):
        before = {"id": 12, "assets": [{"id": 10, "digest": "a", "download_count": 1}]}
        after = {"id": 12, "assets": [{"id": 10, "digest": "a", "download_count": 2}]}
        self.assertTrue(rc.same_release(before, after))
        for key, value in [("id", 11), ("digest", "b"), ("name", "replacement")]:
            self.assertFalse(rc.same_release(before, {"id": 12, "assets": [{**after["assets"][0], key: value}]}))
        self.assertFalse(rc.same_release(before, {**after, "id": 13}))

    def test_dispatch_and_verified_job_names(self):
        workflows = ROOT / ".github" / "workflows"
        candidate = (workflows / "rc-candidate.yml").read_text(encoding="utf-8")
        for name in ("rc-candidate", "stable-rc-dry-run", "stable-rc-publish"):
            text = (workflows / (name + ".yml")).read_text(encoding="utf-8")
            for guard in ("github.actor == github.repository_owner", "github.triggering_actor == github.repository_owner",
                          "github.ref == 'refs/heads/develop'", "inputs.release_command == 'Готовим релиз'", "inputs.source_sha == github.sha"):
                self.assertLess(text.index(guard), text.index("uses: actions/checkout"))
            self.assertIn("GH_TOKEN: ${{ github.token }}", text)
            self.assertIn("ref: ${{ github.sha }}", text)
            self.assertNotIn("ref: ${{ inputs.source_sha }}", text)
            if name != "rc-candidate":
                job = candidate.split("  rc:\n    name: ", 1)[1].splitlines()[0]
                self.assertIn(f"--job '{job}'", text)
        if "core-candidate.yml" in candidate:
            self.assertIn("--job 'Core / Windows'", candidate)

    def test_dev_is_cheap_and_cancels_superseded_pr_checks(self):
        text = (ROOT / ".github" / "workflows" / "dev-candidate.yml").read_text(encoding="utf-8")
        self.assertIn("- develop", text)
        self.assertIn("- 'feature/**'", text)
        self.assertIn("cancel-in-progress: true", text)
        self.assertIn("dev-check", text)
        for forbidden in ("cargo build", "cargo test", "cargo nextest", "npm ci", "gh release create", "contents: write", "windows-latest"):
            self.assertNotIn(forbidden, text)
        self.assertIn("Rust native verification: REQUIRED / NOT_RUN", text)
        self.assertNotIn("  native:", text)


    def test_rc_reuses_one_production_artifact_and_dry_run_is_read_only(self):
        candidate = (ROOT / ".github" / "workflows" / "rc-candidate.yml").read_text(encoding="utf-8")
        stable = (ROOT / ".github" / "workflows" / "stable-rc-dry-run.yml").read_text(encoding="utf-8")
        self.assertEqual(candidate.count("actions/download-artifact@"), 1)
        self.assertIn("artifact-ids:", candidate)
        self.assertNotIn("artifact-id:", candidate)
        self.assertIn("Create immutable RC manifest", candidate)
        self.assertIn("--proof review-proof.json", candidate)
        self.assertIn("--dispatch-sha", candidate)
        self.assertIn("DRM_REVIEW_REVIEWER: ${{ vars.DRM_REVIEW_REVIEWER }}", candidate)
        self.assertIn("DRM_PHYSICAL_ACCEPTOR: ${{ vars.DRM_PHYSICAL_ACCEPTOR }}", candidate)
        self.assertNotIn("      review_reviewer:", candidate)
        self.assertIn("review_issue:", candidate)
        self.assertIn("baseline_manifest_sha256:", candidate)
        self.assertIn("pull-requests: read", candidate)
        self.assertIn("ref: ${{ github.sha }}", candidate)
        self.assertIn('test "$(git rev-parse HEAD)" = "$DRM_SOURCE_SHA"', candidate)
        self.assertNotIn("git fetch --no-tags origin", candidate)
        for gate in ("fast", "native", "production", "profile"):
            self.assertIn(f"--gate {gate}", candidate)
        for text in (candidate, stable):
            self.assertIn("workflow_dispatch:", text)
            self.assertIn("release_command:", text)
            for forbidden in ("cargo build", "cargo test", "npm ci", "gh release create", "gh release edit", "gh release upload", "contents: write"):
                self.assertNotIn(forbidden, text)
        self.assertIn("--expected-artifact-digest", stable)
        self.assertIn("--step 'Verify independent complete frozen aggregate review'", stable)
        self.assertIn("artifact-ids:", stable)
        self.assertNotIn("artifact-id:", stable)
        self.assertIn("rc_release.py plan", stable)
        self.assertIn("baseline-after.json", stable)

    def test_protected_publication_has_global_lock_cas_physical_review_and_rollback(self):
        actual = (ROOT / ".github" / "workflows" / "stable-rc-publish.yml").read_text(encoding="utf-8")
        previous = (ROOT / ".github" / "workflows" / "stable-promotion.yml").read_text(encoding="utf-8")
        protected = (ROOT / ".github" / "workflows" / "protected-preview.yml").read_text(encoding="utf-8")
        self.assertIn("group: stable-publication-global", actual)
        self.assertIn("group: stable-publication-global", previous)
        self.assertIn("DRM_PUBLICATION_LOCK: stable-publication-global", actual)
        self.assertIn("physical_comment_id:", actual)
        self.assertIn("physical_evidence_sha256:", actual)
        self.assertIn("DRM_PHYSICAL_ACCEPTOR: ${{ vars.DRM_PHYSICAL_ACCEPTOR }}", actual)
        self.assertNotIn("      physical_acceptor:", actual)
        self.assertNotIn("physical_evidence_json:", actual)
        self.assertNotIn("rc_dispatch_sha:", actual)
        self.assertIn("issues: read", actual)
        self.assertIn("pull-requests: read", actual)
        self.assertIn("review_pr:", actual)
        self.assertIn("review_issue:", actual)
        self.assertIn("review_comment_id:", actual)
        self.assertIn("review_evidence_sha256:", actual)
        self.assertIn("baseline_sha:", actual)
        self.assertIn("DRM_REVIEW_REVIEWER: ${{ vars.DRM_REVIEW_REVIEWER }}", actual)
        self.assertNotIn("      review_reviewer:", actual)
        self.assertIn("verify-review", actual)
        self.assertIn("--physical-comment-id", actual)
        self.assertIn("--physical-proof-output physical-proof.json", actual)
        self.assertIn("--review-proof-output review-proof.json", actual)
        self.assertIn("rc_release.py publish", actual)
        self.assertIn("--expected-artifact-digest", actual)
        self.assertIn("artifact-ids:", actual)
        self.assertNotIn("artifact-id:", actual)
        self.assertIn("--mode update", actual)
        self.assertIn("--primary-asset drmbuildmanager.exe", actual)
        self.assertIn("promote-stable.ps1 -Publish", previous)
        self.assertIn("if: inputs.operation == 'publish'", protected)
        self.assertIn("if: inputs.operation == 'recover'", protected)
        self.assertNotIn("if: false && inputs.operation", protected)
        for forbidden in ("cargo build", "cargo test", "npm ci"):
            self.assertNotIn(forbidden, actual)

    def test_broad_compiled_fallbacks_are_disabled_without_retiring_legacy_routes(self):
        production = (ROOT / ".github" / "workflows" / "studio-production.yml").read_text(encoding="utf-8")
        self.assertNotIn("studio-compiled-compact-vulkan-v6-", production)
        self.assertIn("cancel-in-progress: ${{ github.event_name != 'workflow_dispatch' }}", production)
        modular = (ROOT / ".github" / "workflows" / "local-modular.yml").read_text(encoding="utf-8")
        self.assertNotIn("components-${{ steps.studio.outputs.prefix }}", modular)


if __name__ == "__main__":
    unittest.main()
