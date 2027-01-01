from __future__ import annotations

import argparse
import copy
import hashlib
import importlib.util
import json
import os
import shutil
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
HEAD = "b" * 40
OLD_SOURCE = "0" * 40
TREE = "c" * 40
RECIPE = "d" * 40
ENVIRONMENT = "e" * 40
PARENT = "f" * 40
BLOB = "1" * 40
REVIEWER = "lead"
ACCEPTOR = "acceptor"
AUTHOR = "author"
EARLIER_AUTHOR = "earlier"
BASELINE_TREE = "3" * 40
REVIEW_ISSUE = 109
REVIEW_COMMENT = 501


def write_json(path: Path, value: object) -> None:
    path.write_text(json.dumps(value, sort_keys=True), encoding="utf-8")


def file_record(path: Path, name: str, asset_id: int) -> dict[str, object]:
    data = path.read_bytes()
    return {
        "id": asset_id,
        "name": name,
        "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
        "size": len(data),
    }


def proof(source: str, gates: list[str]) -> dict[str, object]:
    return {"status": "PASS", "source_sha": source, "gates": gates, "run": {}, "jobs": [], "artifacts": []}


class MockTransport:
    def __init__(self, root: Path):
        self.root = root
        self.releases: dict[str, dict[str, object]] = {}
        self.directories: dict[str, Path] = {}
        self.mutations: list[str] = []
        self.fail_create = False
        self.fail_upload_at = 0
        self.fail_edit_at = 0
        self.fail_cas_upload_at = 0
        self.upload_attempts = 0
        self.upload_count = 0
        self.edit_count = 0
        self.next_asset_id = 1000

    def add_release(self, tag: str, metadata: dict[str, object], source: Path) -> None:
        self.releases[tag] = copy.deepcopy(metadata)
        target = self.root / "remote" / tag
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(source, target)
        self.directories[tag] = target

    def get_release(self, tag: str) -> dict[str, object]:
        if tag not in self.releases:
            raise rc.ReleaseError("HTTP 404")
        return copy.deepcopy(self.releases[tag])

    def get_release_optional(self, tag: str) -> dict[str, object] | None:
        return self.get_release(tag) if tag in self.releases else None

    def download_release(self, tag: str, directory: Path) -> None:
        require = self.releases.get(tag)
        if require is None:
            raise rc.ReleaseError("HTTP 404")
        shutil.copytree(self.directories[tag], directory, dirs_exist_ok=True)

    def create_release(self, tag: str, source_sha: str, title: str, notes: str) -> dict[str, object]:
        if self.fail_create:
            raise rc.ReleaseError("Injected pre-mutation create failure")
        self.mutations.append("create:" + tag)
        if tag in self.releases:
            raise rc.ReleaseError("Target already exists")
        metadata = {
            "id": 200,
            "tag_name": tag,
            "target_commitish": source_sha,
            "name": title,
            "body": notes,
            "draft": True,
            "prerelease": False,
            "latest": False,
            "assets": [],
        }
        self.releases[tag] = metadata
        self.directories[tag] = self.root / "remote" / tag
        self.directories[tag].mkdir(parents=True)
        return self.get_release(tag)

    def upload_asset(self, tag: str, release_id: int, path: Path, expected: dict[str, object] | None) -> dict[str, object]:
        self.upload_attempts += 1
        current = self.get_release(tag)
        if self.fail_cas_upload_at == self.upload_attempts:
            raise rc.ReleaseError("Injected pre-mutation asset CAS failure")
        rc.require_asset_cas(current, release_id, path.name, expected)
        self.upload_count += 1
        data = path.read_bytes()
        asset = {
            "id": self.next_asset_id,
            "name": path.name,
            "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
            "size": len(data),
        }
        self.next_asset_id += 1
        assets = [item for item in current["assets"] if item["name"] != path.name]
        assets.append(asset)
        current["assets"] = assets
        self.releases[tag] = current
        shutil.copyfile(path, self.directories[tag] / path.name)
        self.mutations.append("upload:" + path.name)
        if self.fail_upload_at == self.upload_count:
            raise rc.PublicationError("Injected upload failure")
        return self.get_release(tag)

    def edit_release(self, tag: str, release_id: int, expected: dict[str, object], title: str, notes: str, draft: bool, prerelease: bool, latest: bool | None) -> dict[str, object]:
        current = self.get_release(tag)
        if current.get("id") != release_id or current != expected:
            raise rc.ReleaseError("Release CAS mismatch")
        self.edit_count += 1
        self.mutations.append("edit:" + tag)
        if self.fail_edit_at == self.edit_count:
            raise rc.PublicationError("Injected edit failure")
        current["name"] = title
        current["body"] = notes
        current["draft"] = draft
        current["prerelease"] = prerelease
        if latest is not None:
            current["latest"] = latest
        self.releases[tag] = current
        return self.get_release(tag)

    def delete_release(self, tag: str, release_id: int, expected: dict[str, object]) -> None:
        current = self.get_release(tag)
        if current.get("id") != release_id or current != expected:
            raise rc.ReleaseError("Release CAS mismatch")
        self.mutations.append("delete:" + tag)
        del self.releases[tag]


class MockGitHubTransport:
    def __init__(self, responses: dict[str, object]):
        self.responses = responses
        self.requests: list[tuple[str, str]] = []

    def get(self, repo: str, path: str) -> object:
        self.requests.append((repo, path))
        if repo != REPO or path not in self.responses:
            raise rc.ReleaseError(f"HTTP 404 {repo}/{path}")
        value = self.responses[path]
        if isinstance(value, Exception):
            raise value
        return copy.deepcopy(value)

    def get_bytes(self, repo: str, path: str) -> bytes:
        self.requests.append((repo, path))
        if repo != REPO or path not in self.responses or not isinstance(self.responses[path], bytes):
            raise rc.ReleaseError(f"HTTP 404 {repo}/{path}")
        return self.responses[path]


class PublicationFixture:
    def __init__(self, root: Path, mode: str):
        self.root = root
        self.mode = mode
        self.candidate = root / "candidate"
        self.candidate.mkdir()
        (self.candidate / "drmbuildmanager.exe").write_bytes(b"candidate-exe")
        write_json(self.candidate / "update.json", {"version": "0.2.0", "sourceSha": SOURCE})
        fast = root / "fast.json"
        production = root / "production.json"
        review = root / "review.json"
        write_json(fast, proof(SOURCE, ["fast", "native"]))
        write_json(production, proof(SOURCE, ["production", "profile"]))
        write_json(review, proof(SOURCE, ["review"]))
        manifest_args = argparse.Namespace(
            root=self.candidate,
            project="drmBuildManager",
            cycle_id="cycle-1",
            source_sha=SOURCE,
            tree_sha=TREE,
            version="0.2.0",
            recipe=".github/workflows/studio-production.yml",
            recipe_sha=RECIPE,
            environment_recipe=".github/actions/dbm-cache/action.yml",
            environment_recipe_sha=ENVIRONMENT,
            proof=[str(fast), str(production), str(review)],
        )
        self.manifest_sha = rc.create_manifest(manifest_args)["manifest_sha256"]
        self.baseline = root / "baseline"
        self.baseline.mkdir()
        (self.baseline / "drmbuildmanager.exe").write_bytes(b"baseline-exe")
        write_json(self.baseline / "update.json", {"version": "0.1.0", "sourceSha": OLD_SOURCE})
        self.baseline_tag = "latest" if mode == "update" else "v0.1.0"
        self.metadata = {
            "id": 99,
            "tag_name": self.baseline_tag,
            "target_commitish": OLD_SOURCE,
            "name": "Stable old",
            "body": "old notes",
            "draft": False,
            "prerelease": False,
            "latest": True,
            "assets": [
                file_record(self.baseline / "drmbuildmanager.exe", "drmbuildmanager.exe", 101),
                file_record(self.baseline / "update.json", "update.json", 102),
            ],
        }
        self.before = root / "before.json"
        self.after = root / "after.json"
        write_json(self.before, self.metadata)
        write_json(self.after, self.metadata)
        self.pr = 111
        self.issue = 108
        self.comment_id = 500
        manifest_value = json.loads((self.candidate / "rc-manifest.json").read_text(encoding="utf-8"))
        self.physical_evidence = {
            "schema": "drm.physical-evidence.v2",
            "project": "drmBuildManager",
            "cycle_id": "cycle-1",
            "source_sha": SOURCE,
            "manifest_sha256": self.manifest_sha,
            "result": "PASS",
            "windows10": True,
            "windows_architecture": "x64",
            "acceptor": ACCEPTOR,
            "tested_at": "2027-01-01T12:00:00Z",
            "artifacts": [{"path": record["path"], "sha256": record["sha256"], "bytes": record["bytes"]} for record in manifest_value["payload"]],
        }
        comparison = {
            "status": "ahead",
            "merge_base_commit": {"sha": OLD_SOURCE},
            "files": [{"filename": "README.md", "previous_filename": None, "status": "modified", "sha": BLOB}],
            "commits": [
                {"sha": PARENT, "author": {"login": EARLIER_AUTHOR}},
                {"sha": HEAD, "author": {"login": AUTHOR}},
                {"sha": SOURCE, "author": {"login": AUTHOR}},
            ],
        }
        self.comparison = comparison
        reviewed_files = rc.comparison_files(comparison)
        encoded_diff = json.dumps(reviewed_files, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
        self.review_evidence = {
            "schema": "drm.rc-review.v1",
            "repo": REPO,
            "cycle_id": "cycle-1",
            "baseline_sha": OLD_SOURCE,
            "baseline_release_id": 99,
            "baseline_manifest_sha256": rc.digest(self.baseline / "update.json"),
            "baseline_tree_sha": BASELINE_TREE,
            "source_sha": SOURCE,
            "source_tree_sha": TREE,
            "diff_sha256": hashlib.sha256(encoded_diff).hexdigest(),
            "commit_shas": sorted([PARENT, HEAD, SOURCE]),
            "result": "APPROVED",
            "reviewer": REVIEWER,
            "reviewed_at": "2027-01-01T11:30:00Z",
        }
        issue_url = f"https://github.com/{REPO}/issues/{self.issue}"
        review_url = f"https://github.com/{REPO}/issues/{REVIEW_ISSUE}"
        self.responses = {
            f"pulls/{self.pr}": {
                "number": self.pr,
                "head": {"sha": HEAD, "repo": {"full_name": REPO}},
                "base": {"ref": "develop", "sha": PARENT, "repo": {"full_name": REPO}},
                "user": {"login": AUTHOR},
                "merged": True,
                "merged_at": "2027-01-01T11:00:00Z",
                "merge_commit_sha": SOURCE,
                "html_url": f"https://github.com/{REPO}/pull/{self.pr}",
            },
            f"pulls/{self.pr}/reviews?per_page=100": [{
                "state": "APPROVED",
                "commit_id": HEAD,
                "user": {"login": REVIEWER},
                "author_association": "MEMBER",
                "html_url": f"https://github.com/{REPO}/pull/{self.pr}#pullrequestreview-1",
            }],
            f"pulls/{self.pr}/commits?per_page=100": [{"sha": HEAD, "author": {"login": AUTHOR}}],
            f"commits/{SOURCE}": {"sha": SOURCE, "parents": [{"sha": PARENT}, {"sha": HEAD}], "commit": {"tree": {"sha": TREE}}},
            f"commits/{OLD_SOURCE}": {"sha": OLD_SOURCE, "parents": [], "commit": {"tree": {"sha": BASELINE_TREE}}},
            f"releases/tags/{self.baseline_tag}": copy.deepcopy(self.metadata),
            f"compare/{OLD_SOURCE}...{SOURCE}?per_page=100": copy.deepcopy(comparison),
            "git/refs/heads/develop": {"ref": "refs/heads/develop", "object": {"type": "commit", "sha": SOURCE}},
            f"compare/{SOURCE}...{SOURCE}?per_page=100": {"status": "identical", "merge_base_commit": {"sha": SOURCE}, "files": []},
            f"issues/{REVIEW_ISSUE}": {
                "number": REVIEW_ISSUE,
                "locked": True,
                "repository_url": f"https://api.github.com/repos/{REPO}",
                "html_url": review_url,
            },
            f"issues/comments/{REVIEW_COMMENT}": {
                "id": REVIEW_COMMENT,
                "issue_url": f"https://api.github.com/repos/{REPO}/issues/{REVIEW_ISSUE}",
                "html_url": f"{review_url}#issuecomment-{REVIEW_COMMENT}",
                "user": {"login": REVIEWER},
                "author_association": "MEMBER",
                "minimized": False,
                "created_at": "2027-01-01T11:30:00Z",
                "updated_at": "2027-01-01T11:30:00Z",
                "body": "",
            },
            f"issues/{self.issue}": {
                "number": self.issue,
                "locked": True,
                "repository_url": f"https://api.github.com/repos/{REPO}",
                "html_url": issue_url,
            },
            f"issues/comments/{self.comment_id}": {
                "id": self.comment_id,
                "issue_url": f"https://api.github.com/repos/{REPO}/issues/{self.issue}",
                "html_url": f"{issue_url}#issuecomment-{self.comment_id}",
                "user": {"login": ACCEPTOR},
                "author_association": "COLLABORATOR",
                "minimized": False,
                "created_at": "2027-01-01T12:01:00Z",
                "updated_at": "2027-01-01T12:01:00Z",
                "body": "",
            },
        }
        self.responses["releases/assets/102"] = (self.baseline / "update.json").read_bytes()
        self.github = MockGitHubTransport(self.responses)
        self.transport = MockTransport(root)
        self.transport.add_release(self.baseline_tag, self.metadata, self.baseline)
        self.args = argparse.Namespace(
            repo=REPO,
            owner=OWNER,
            mode=mode,
            candidate_root=self.candidate,
            project="drmBuildManager",
            cycle_id="cycle-1",
            source_sha=SOURCE,
            version="0.2.0",
            manifest_sha256=self.manifest_sha,
            primary_asset="drmbuildmanager.exe",
            pr=self.pr,
            reviewer=REVIEWER,
            actor=OWNER,
            baseline_sha=OLD_SOURCE,
            review_issue=REVIEW_ISSUE,
            review_comment_id=REVIEW_COMMENT,
            review_evidence_sha256="",
            physical_issue=self.issue,
            physical_comment_id=self.comment_id,
            physical_evidence_sha256="",
            physical_acceptor=ACCEPTOR,
            physical_proof_output=root / "physical-proof.json",
            review_proof_output=root / "review-proof.json",
            baseline_root=self.baseline,
            baseline_before=self.before,
            baseline_after=self.after,
            baseline_id=99,
            baseline_tag=self.baseline_tag,
            baseline_version="0.1.0",
            baseline_manifest="update.json",
            baseline_manifest_sha256=rc.digest(self.baseline / "update.json"),
            output=root / "publication-report.json",
        )
        self.refresh_review()
        self.refresh_physical()

    def refresh_review(self) -> None:
        body = json.dumps(self.review_evidence, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        self.responses[f"issues/comments/{REVIEW_COMMENT}"]["body"] = body
        self.args.review_evidence_sha256 = hashlib.sha256(body.encode("utf-8")).hexdigest()

    def refresh_physical(self) -> None:
        body = json.dumps(self.physical_evidence, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        self.responses[f"issues/comments/{self.comment_id}"]["body"] = body
        self.args.physical_evidence_sha256 = hashlib.sha256(body.encode("utf-8")).hexdigest()

    def publish(self) -> dict[str, object]:
        return rc.publish_release(self.args, self.transport, self.github)

    def verify_review(self) -> dict[str, object]:
        return rc.verify_review(self.args, self.github)

    def refresh_update_baseline(self) -> None:
        published = self.transport.get_release("latest")
        self.responses[f"releases/tags/{self.baseline_tag}"] = copy.deepcopy(published)
        self.baseline = self.root / "published-baseline"
        shutil.copytree(self.transport.directories["latest"], self.baseline)
        for asset in published.get("assets") or []:
            if asset.get("name") == "update.json":
                self.responses[f"releases/assets/{asset['id']}"] = (self.baseline / "update.json").read_bytes()
        self.args.baseline_root = self.baseline
        self.args.baseline_version = "0.2.0"
        self.args.baseline_manifest_sha256 = rc.digest(self.baseline / "update.json")
        write_json(self.before, published)
        write_json(self.after, published)

    def use_checksum_baseline(self) -> Path:
        primary = self.args.primary_asset
        manifest = self.baseline / "SHA256SUMS.txt"
        primary_sha = hashlib.sha256((self.baseline / primary).read_bytes()).hexdigest()
        manifest.write_text(f"{primary_sha}  {primary}\n", encoding="ascii")
        (self.baseline / "update.json").unlink()
        self.metadata["assets"] = [
            file_record(self.baseline / primary, primary, 101),
            file_record(manifest, manifest.name, 103),
        ]
        self.transport.releases[self.baseline_tag] = copy.deepcopy(self.metadata)
        remote = self.transport.directories[self.baseline_tag]
        (remote / "update.json").unlink()
        shutil.copyfile(manifest, remote / manifest.name)
        self.args.baseline_manifest = manifest.name
        self.args.baseline_manifest_sha256 = rc.digest(manifest)
        self.responses[f"releases/tags/{self.baseline_tag}"] = copy.deepcopy(self.metadata)
        self.responses["releases/assets/103"] = manifest.read_bytes()
        self.review_evidence["baseline_manifest_sha256"] = self.args.baseline_manifest_sha256
        self.refresh_review()
        write_json(self.before, self.metadata)
        write_json(self.after, self.metadata)
        return manifest


class PublicationTests(unittest.TestCase):
    def setUp(self):
        self.old_lock = os.environ.get("DRM_PUBLICATION_LOCK")
        os.environ["DRM_PUBLICATION_LOCK"] = rc.PUBLICATION_LOCK

    def tearDown(self):
        if self.old_lock is None:
            os.environ.pop("DRM_PUBLICATION_LOCK", None)
        else:
            os.environ["DRM_PUBLICATION_LOCK"] = self.old_lock

    def assert_rejected_without_mutation(self, mutate) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            mutate(fixture)
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])
            self.assertFalse(fixture.args.output.exists())

    def test_review_supports_merge_squash_and_later_develop(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            result = fixture.verify_review()
            self.assertEqual(result["merge_method"], "merge")
            self.assertEqual(result["head"], HEAD)
            self.assertEqual(result["source_sha"], SOURCE)
            self.assertEqual(result["baseline_sha"], OLD_SOURCE)
            self.assertEqual(result["commits"], sorted([PARENT, HEAD, SOURCE]))
            fixture.responses[f"commits/{SOURCE}"]["parents"] = [{"sha": PARENT}]
            self.assertEqual(fixture.verify_review()["merge_method"], "squash")
            fixture.args.dispatch_sha = SOURCE
            self.assertEqual(fixture.verify_review()["dispatch_sha"], SOURCE)
            fixture.args.dispatch_sha = HEAD
            with self.assertRaises(rc.ReleaseError):
                fixture.verify_review()
            fixture.args.dispatch_sha = SOURCE
            later = "2" * 40
            fixture.responses["git/refs/heads/develop"]["object"]["sha"] = later
            fixture.responses[f"compare/{SOURCE}...{later}?per_page=100"] = {"status": "ahead", "merge_base_commit": {"sha": SOURCE}, "files": []}
            result = fixture.verify_review()
            self.assertEqual(result["source_sha"], SOURCE)
            self.assertEqual(result["develop_sha"], later)

    def test_review_rejects_unreviewed_earlier_parent_authors_and_substitution(self):
        def omit_earlier(fixture):
            fixture.review_evidence["commit_shas"] = sorted([HEAD, SOURCE])
            fixture.refresh_review()

        def earlier_reviewer(fixture):
            fixture.responses[f"compare/{OLD_SOURCE}...{SOURCE}?per_page=100"]["commits"][0]["author"]["login"] = REVIEWER

        def earlier_acceptor(fixture):
            fixture.responses[f"compare/{OLD_SOURCE}...{SOURCE}?per_page=100"]["commits"][0]["author"]["login"] = ACCEPTOR

        def foreign_reviewer(fixture):
            fixture.responses[f"issues/comments/{REVIEW_COMMENT}"]["user"]["login"] = "mallory"

        def edited_comment(fixture):
            fixture.responses[f"issues/comments/{REVIEW_COMMENT}"]["updated_at"] = "2027-01-01T13:00:00Z"

        def unlocked_issue(fixture):
            fixture.responses[f"issues/{REVIEW_ISSUE}"]["locked"] = False

        def wrong_baseline(fixture):
            content = json.dumps({"version": "0.1.0", "sourceSha": PARENT}, sort_keys=True).encode("utf-8")
            fixture.responses["releases/assets/102"] = content
            digest = hashlib.sha256(content).hexdigest()
            fixture.responses[f"releases/tags/{fixture.baseline_tag}"]["assets"][1].update({"digest": f"sha256:{digest}", "size": len(content)})
            fixture.args.baseline_manifest_sha256 = digest
            fixture.review_evidence["baseline_manifest_sha256"] = digest
            fixture.refresh_review()

        def substituted_file(fixture):
            fixture.responses[f"compare/{OLD_SOURCE}...{SOURCE}?per_page=100"]["files"][0]["sha"] = "2" * 40

        def dispatch_reviewer(fixture):
            fixture.args.actor = REVIEWER

        for mutate in (omit_earlier, earlier_reviewer, earlier_acceptor, foreign_reviewer, edited_comment, unlocked_issue, wrong_baseline, substituted_file, dispatch_reviewer):
            with self.subTest(mutate=mutate.__name__), tempfile.TemporaryDirectory() as temporary:
                fixture = PublicationFixture(Path(temporary), "create")
                mutate(fixture)
                with self.assertRaises(rc.ReleaseError):
                    fixture.verify_review()

    def test_review_paginates_the_complete_frozen_delta(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            first_path = f"compare/{OLD_SOURCE}...{SOURCE}?per_page=100"
            second_path = first_path + "&page=2"
            first = copy.deepcopy(fixture.comparison)
            first["files"] = [
                {"filename": f"src/file-{index:03}.rs", "previous_filename": None, "status": "modified", "sha": BLOB}
                for index in range(100)
            ]
            second = {
                "status": "ahead",
                "merge_base_commit": {"sha": OLD_SOURCE},
                "files": [{"filename": "src/last.rs", "previous_filename": None, "status": "added", "sha": BLOB}],
                "commits": [],
            }
            fixture.responses[first_path] = first
            fixture.responses[second_path] = second
            files = rc.comparison_files({"files": first["files"] + second["files"]})
            encoded = json.dumps(files, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
            fixture.review_evidence["diff_sha256"] = hashlib.sha256(encoded).hexdigest()
            fixture.refresh_review()
            result = fixture.verify_review()
            self.assertEqual(len(result["files"]), 101)
            self.assertIn((REPO, second_path), fixture.github.requests)
            del fixture.responses[second_path]
            with self.assertRaises(rc.ReleaseError):
                fixture.verify_review()

    def test_physical_evidence_rejects_foreign_self_stale_and_tampering(self):
        def foreign_author(fixture):
            fixture.responses[f"issues/comments/{fixture.comment_id}"]["user"]["login"] = "mallory"

        def untrusted_author(fixture):
            fixture.responses[f"issues/comments/{fixture.comment_id}"]["author_association"] = "NONE"

        def self_acceptance(fixture):
            fixture.responses[f"issues/comments/{fixture.comment_id}"]["user"]["login"] = AUTHOR
            fixture.responses[f"issues/comments/{fixture.comment_id}"]["author_association"] = "OWNER"
            fixture.args.physical_acceptor = AUTHOR
            fixture.physical_evidence["acceptor"] = AUTHOR
            fixture.refresh_physical()

        def stale_sha(fixture):
            fixture.physical_evidence["source_sha"] = OLD_SOURCE
            fixture.refresh_physical()

        def artifact_tamper(fixture):
            fixture.physical_evidence["artifacts"][0]["sha256"] = "0" * 64
            fixture.refresh_physical()

        def manifest_tamper(fixture):
            fixture.physical_evidence["manifest_sha256"] = "0" * 64
            fixture.refresh_physical()

        def missing_source(fixture):
            del fixture.responses[f"issues/comments/{fixture.comment_id}"]

        def body_substitution(fixture):
            fixture.responses[f"issues/comments/{fixture.comment_id}"]["body"] = "{}"

        def wrong_repository(fixture):
            fixture.responses[f"issues/comments/{fixture.comment_id}"]["issue_url"] = f"https://api.github.com/repos/other/repo/issues/{fixture.issue}"

        for mutate in (foreign_author, untrusted_author, self_acceptance, stale_sha, artifact_tamper, manifest_tamper, missing_source, body_substitution, wrong_repository):
            with self.subTest(mutate=mutate.__name__):
                self.assert_rejected_without_mutation(mutate)

    def test_publish_refetches_and_overwrites_local_proof_substitution(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            write_json(fixture.args.review_proof_output, {"status": "PASS", "gate": "review", "source_sha": SOURCE, "reviewer": "mallory"})
            write_json(fixture.args.physical_proof_output, {"status": "PASS", "gate": "physical", "source_sha": SOURCE, "acceptor": "mallory"})
            report = fixture.publish()
            self.assertEqual(report["status"], "PUBLISHED")
            review = json.loads(fixture.args.review_proof_output.read_text(encoding="utf-8"))
            physical = json.loads(fixture.args.physical_proof_output.read_text(encoding="utf-8"))
            self.assertEqual(review["reviewer"], REVIEWER)
            self.assertEqual(review["head"], HEAD)
            self.assertEqual(physical["acceptor"], ACCEPTOR)
            self.assertEqual(physical["source"]["comment_id"], fixture.comment_id)
            self.assertEqual(physical["manifest_sha256"], fixture.manifest_sha)

    def test_create_publication_and_repeat_are_exact_and_idempotent(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            report = fixture.publish()
            self.assertEqual(report["status"], "PUBLISHED")
            self.assertEqual(report["lock"], rc.PUBLICATION_LOCK)
            self.assertEqual(set(report["gates"]), rc.PUBLICATION_GATES)
            target = fixture.transport.get_release("v0.2.0")
            rc.require_release_payload(target, json.loads((fixture.candidate / "rc-manifest.json").read_text(encoding="utf-8"))["payload"])
            mutations = len(fixture.transport.mutations)
            repeated = fixture.publish()
            self.assertEqual(repeated["status"], "ALREADY_PUBLISHED")
            self.assertEqual(len(fixture.transport.mutations), mutations)
            target["body"] = "foreign transaction"
            fixture.transport.releases["v0.2.0"] = target
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(len(fixture.transport.mutations), mutations)

    def test_update_publication_and_repeat_are_idempotent(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "update")
            report = fixture.publish()
            self.assertEqual(report["status"], "PUBLISHED")
            fixture.refresh_update_baseline()
            mutations = len(fixture.transport.mutations)
            repeated = fixture.publish()
            self.assertEqual(repeated["status"], "ALREADY_PUBLISHED")
            self.assertEqual(len(fixture.transport.mutations), mutations)

    def test_create_error_deletes_only_own_target_and_restores_baseline(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            fixture.transport.fail_upload_at = 2
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertIsNone(fixture.transport.get_release_optional("v0.2.0"))
            report = json.loads(fixture.args.output.read_text(encoding="utf-8"))
            self.assertEqual(report["status"], "ROLLED_BACK")
            self.assertEqual(report["rollback"], "PASS")
            self.assertEqual(rc.inventory(fixture.transport.directories[fixture.baseline_tag]), rc.inventory(fixture.baseline))

    def test_update_error_restores_baseline_bytes_and_metadata(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "update")
            fixture.transport.fail_edit_at = 1
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            report = json.loads(fixture.args.output.read_text(encoding="utf-8"))
            self.assertEqual(report["status"], "ROLLED_BACK")
            current = fixture.transport.get_release("latest")
            self.assertEqual(current["name"], "Stable old")
            self.assertEqual(current["body"], "old notes")
            self.assertEqual(rc.inventory(fixture.transport.directories["latest"]), rc.inventory(fixture.baseline))

    def test_rollback_refuses_a_foreign_release_transaction(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            original_create = fixture.transport.create_release

            def foreign_create(tag: str, source_sha: str, title: str, notes: str):
                result = original_create(tag, source_sha, title, notes)
                fixture.transport.releases[tag]["body"] = "foreign transaction"
                return fixture.transport.get_release(tag)

            fixture.transport.create_release = foreign_create
            fixture.transport.fail_upload_at = 1
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.get_release("v0.2.0")["body"], "foreign transaction")
            report = json.loads(fixture.args.output.read_text(encoding="utf-8"))
            self.assertEqual(report["status"], "ROLLBACK_FAILED")

    def test_preflight_and_cas_failures_never_start_mutation_or_rollback(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            fixture.args.physical_evidence_sha256 = "0" * 64
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])
            self.assertFalse(fixture.args.output.exists())
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            changed = fixture.transport.get_release(fixture.baseline_tag)
            changed["name"] = "Concurrent change"
            fixture.transport.releases[fixture.baseline_tag] = changed
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])

    def test_create_and_asset_cas_failures_before_mutation_do_not_roll_back(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            fixture.transport.fail_create = True
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])
            self.assertFalse(fixture.args.output.exists())
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "update")
            fixture.transport.fail_cas_upload_at = 1
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])
            self.assertFalse(fixture.args.output.exists())

    def test_update_rollback_refuses_foreign_metadata(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "update")

            def foreign_edit(tag: str, release_id: int, expected: dict[str, object], title: str, notes: str, draft: bool, prerelease: bool, latest: bool | None):
                current = fixture.transport.get_release(tag)
                current["name"] = "foreign metadata"
                fixture.transport.releases[tag] = current
                raise rc.PublicationError("Injected foreign metadata failure")

            fixture.transport.edit_release = foreign_edit
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.get_release("latest")["name"], "foreign metadata")
            report = json.loads(fixture.args.output.read_text(encoding="utf-8"))
            self.assertEqual(report["status"], "ROLLBACK_FAILED")

    def test_checksum_baseline_create_repeat_and_tamper_fail_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            fixture.use_checksum_baseline()
            report = fixture.publish()
            self.assertEqual(report["status"], "PUBLISHED")
            mutations = len(fixture.transport.mutations)
            repeated = fixture.publish()
            self.assertEqual(repeated["status"], "ALREADY_PUBLISHED")
            self.assertEqual(len(fixture.transport.mutations), mutations)
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            manifest = fixture.use_checksum_baseline()
            manifest.write_text(f"{'0' * 64}  {fixture.args.primary_asset}\n", encoding="ascii")
            fixture.args.baseline_manifest_sha256 = rc.digest(manifest)
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])
            self.assertFalse(fixture.args.output.exists())

    def test_global_lock_is_mandatory(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = PublicationFixture(Path(temporary), "create")
            os.environ["DRM_PUBLICATION_LOCK"] = "wrong-lock"
            with self.assertRaises(rc.ReleaseError):
                fixture.publish()
            self.assertEqual(fixture.transport.mutations, [])


if __name__ == "__main__":
    unittest.main()
