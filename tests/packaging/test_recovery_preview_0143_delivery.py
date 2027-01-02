"""Offline-only tests of exact activation, transaction ownership and rollback."""
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/release"))
import recovery_preview_0143_delivery as d
from test_protected_preview import FakeApi, fixture, ENV, SRC, OLD_SRC, STABLE_SRC

HEAD = "a" * 40
PLAN_DIGEST = "b" * 64
APPROVAL = f"DBM-APPROVAL: PUBLISH preview-0.1.43 {HEAD} 200:{PLAN_DIGEST}"


class ActivationTests(unittest.TestCase):
    def setUp(self):
        self.pr = {"draft": False, "labels": [{"name": d.PUBLISH_LABEL}], "body": APPROVAL}

    def test_exact_owner_marker(self):
        self.assertEqual(d.authorization(self.pr, "publish", HEAD), (200, PLAN_DIGEST, None))

    def test_draft_write_refused(self):
        self.pr["draft"] = True
        with self.assertRaisesRegex(RuntimeError, "No writes from Draft"):
            d.authorization(self.pr, "publish", HEAD)

    def test_missing_label(self):
        self.pr["labels"] = []
        with self.assertRaisesRegex(RuntimeError, "label required"):
            d.authorization(self.pr, "publish", HEAD)

    def test_mismatched_sha(self):
        with self.assertRaisesRegex(RuntimeError, "Approval HEAD"):
            d.authorization(self.pr, "publish", "c" * 40)

    def test_marker_not_explicit(self):
        self.pr["body"] = "Example: " + APPROVAL
        with self.assertRaisesRegex(RuntimeError, "Exactly one"):
            d.authorization(self.pr, "publish", HEAD)

    def test_duplicate_approval_refused(self):
        self.pr["body"] += "\n" + APPROVAL
        with self.assertRaisesRegex(RuntimeError, "Exactly one"):
            d.authorization(self.pr, "publish", HEAD)

    def test_recover_requires_failed_id(self):
        self.pr["labels"] = [{"name": d.RECOVER_LABEL}]
        self.pr["body"] = APPROVAL.replace("PUBLISH", "RECOVER") + " 900"
        self.assertEqual(d.authorization(self.pr, "recover", HEAD), (200, PLAN_DIGEST, 900))
        self.pr["body"] = self.pr["body"].rsplit(" ", 1)[0]
        with self.assertRaisesRegex(RuntimeError, "Approval HEAD"):
            d.authorization(self.pr, "recover", HEAD)


class TransactionTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.api = FakeApi()
        self.g = d.Delivery(self.api, self.root, dict(ENV), "publish")
        old = fixture(self.g.bundle / "previous", "0.1.42", OLD_SRC)
        stable = fixture(self.g.bundle / "stable", "0.1.38", STABLE_SRC)
        new = fixture(self.g.bundle / "candidate", "0.1.43", SRC)
        old_release = self.api.add_release(1, "preview", self.g.bundle / "previous")
        stable_release = self.api.add_release(2, "latest", self.g.bundle / "stable")
        self.c = {"source": SRC, "version": "0.1.43", "fast": {"run": 100}, "candidateHashes": new,
                  "channels": {"preview": {"meta": self.g.meta(old_release), "assets": self.g.fingerprint(1)},
                               "stable": {"meta": self.g.meta(stable_release), "assets": self.g.fingerprint(2)}}}
        self.s = d.state(self.g, self.c, 88)
        self.old = old
        self.stable = stable

    def execute(self, e2e_error=None, approval_error=None):
        def approve():
            if approval_error:
                raise RuntimeError(approval_error)
        with patch.object(d, "fresh"), patch.object(d, "check_refs"), patch.object(
            self.g, "e2e", side_effect=RuntimeError(e2e_error) if e2e_error else None
        ):
            d.publish(self.g, self.c, 155, HEAD, 88, approve)

    def restored(self):
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(1)), self.old)
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(2)), self.stable)
        self.assertEqual(self.api.releases[1]["body"], "baseline")
        self.assertFalse(self.g.marker.exists())

    def test_successful_transaction_exact_preview_only(self):
        self.execute()
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(1)), self.c["candidateHashes"])
        self.assertEqual(self.g.hashes_of(self.g.fingerprint(2)), self.stable)
        self.assertFalse(self.g.marker.exists())
        self.assertNotIn(3, self.api.releases)
        self.assertTrue((self.g.evidence / "recovery-delivery-result.json").exists())
        self.assertIn("Protected delivery run 88 attempt 1.", self.api.releases[1]["body"])

    def test_e2e_failure_rolls_back(self):
        with self.assertRaisesRegex(RuntimeError, "E2E failed"):
            self.execute(e2e_error="E2E failed")
        self.restored()

    def test_upload_failure_rolls_back(self):
        self.api.fail_upload = (1, "drmbuildmanager.exe")
        with self.assertRaisesRegex(RuntimeError, "partial upload"):
            self.execute()
        self.restored()

    def test_starter_asset_rollback(self):
        self.api.starter_upload = (1, "update.json")
        with self.assertRaises(Exception):
            self.execute()
        self.restored()

    def test_cas_changed_before_probe(self):
        self.api.releases[1]["body"] = "foreign"
        with self.assertRaisesRegex(RuntimeError, "Preview changed"):
            self.execute()
        self.assertEqual(self.api.writes, [])

    def test_stable_changed_blocks_transaction(self):
        self.api.releases[2]["body"] = "new stable"
        with self.assertRaisesRegex(RuntimeError, "Stable changed"):
            self.execute()
        self.assertEqual(self.api.writes, [])

    def test_approval_revoked_after_probe(self):
        with self.assertRaisesRegex(RuntimeError, "revoked"):
            self.execute(approval_error="revoked")
        self.restored()
        self.assertFalse(any(path == "/releases/1" for _, path in self.api.writes))

    def test_write_guard_inactive(self):
        with self.assertRaisesRegex(RuntimeError, "inactive"):
            self.g.call("/releases/1", "PATCH", {})
        self.assertEqual(self.api.writes, [])

    def test_plan_cannot_mutate_even_with_state(self):
        self.g.mode = "plan"
        self.g.s = self.s
        with self.assertRaisesRegex(RuntimeError, "inactive"):
            self.g.call("/releases/1", "PATCH", self.g.pending_meta(self.s))
        self.assertEqual(self.api.writes, [])

    def test_unrelated_patch_refused(self):
        self.g.s = self.s
        with self.assertRaisesRegex(RuntimeError, "Unexpected release metadata"):
            self.g.call("/releases/1", "PATCH", {"name": "unrelated"})
        self.assertEqual(self.api.writes, [])

    def test_stable_and_refs_never_write(self):
        self.g.s = self.s
        for path, method in [("/releases/2", "PATCH"), ("/git/refs/heads/main", "PATCH"),
                             ("/releases/2", "DELETE"), ("/releases/assets/999", "DELETE")]:
            with self.assertRaisesRegex(RuntimeError, "outside"):
                self.g.call(path, method)
        self.assertEqual(self.api.writes, [])

    def test_write_requires_owned_marker(self):
        self.g.s = self.s
        self.g.marker.write_text("{}")
        aid = self.api.tables[1]["drmbuildmanager.exe"]["id"]
        with self.assertRaisesRegex(RuntimeError, "No owned public transaction"):
            self.g.call(f"/releases/assets/{aid}", "DELETE")
        self.assertEqual(self.api.writes, [])

    def test_replay_after_success_fails_cas(self):
        self.execute()
        with self.assertRaisesRegex(RuntimeError, "Preview changed"):
            self.g.check_unchanged(self.s)

    def test_runner_loss_recovery_only_own_mixed_bytes(self):
        self.g.s = self.s
        self.g.marker.write_text("{}")
        self.g.call("/releases/1", "PATCH", self.g.pending_meta(self.s))
        self.g.write_payload(self.s, 1, self.g.bundle / "candidate")
        self.g.mode = "recover"
        self.g.marker.unlink()
        self.g.rollback(self.s)
        self.restored()

    def test_recovery_refuses_foreign_marker(self):
        self.g.s = self.s
        self.g.mode = "recover"
        self.api.releases[1]["body"] = "new unrelated transaction"
        with self.assertRaisesRegex(RuntimeError, "Unrelated Preview"):
            self.g.rollback(self.s)
        self.assertEqual(self.api.writes, [])

    def test_recovery_refuses_foreign_asset(self):
        self.g.s = self.s
        self.g.mode = "recover"
        self.api.releases[1].update(self.g.pending_meta(self.s))
        self.api.add_asset(1, "drmbuildmanager.exe", b"unrelated binary")
        with self.assertRaisesRegex(RuntimeError, "Unrelated Preview asset"):
            self.g.rollback(self.s)
        self.assertEqual(self.api.writes, [])


class RebindTests(unittest.TestCase):
    def setUp(self):
        self.c = {"main": "1" * 40, "source": "2" * 40, "acceptedPr": 153,
                  "builderTree": "3" * 40}
        self.routes = {}
        for branch, sha in (("main", self.c["main"]), ("develop", d.DEVELOP_SHA), (d.BRANCH, HEAD)):
            self.routes["/git/ref/heads/" + branch] = {"object": {"type": "commit", "sha": sha}}
        for n, head, merged in ((153, self.c["source"], self.c["source"]), (155, d.OLD_GATE_SHA, d.DEVELOP_SHA)):
            self.routes[f"/pulls/{n}"] = {"number": n, "state": "closed", "merged": True,
                "merge_commit_sha": merged, "head": {"sha": head, "repo": {"full_name": d.REPO}},
                "base": {"ref": "develop", "repo": {"full_name": d.REPO}}}
        self.routes["/git/commits/" + d.OLD_GATE_SHA] = {"sha": d.OLD_GATE_SHA,
            "tree": {"sha": d.DEVELOP_TREE}, "parents": [{"sha": d.PREFLIGHT_SHA}]}
        self.routes["/pulls/156"] = {"state": "open", "head": {"sha": HEAD}, "base": {"sha": d.DEVELOP_SHA}}
        self.gate = type("Gate", (), {"call": lambda _, path: self.routes[path]})()

    def test_exact_rebind_preserves_source(self):
        d.check_refs(self.gate, 156, HEAD, self.c)
        self.assertNotEqual(d.DEVELOP_SHA, self.c["source"])

    def test_develop_movement_rejected(self):
        self.routes["/git/ref/heads/develop"]["object"]["sha"] = self.c["source"]
        with self.assertRaisesRegex(RuntimeError, "Ref moved: develop"):
            d.check_refs(self.gate, 156, HEAD, self.c)

    def test_wrong_merged_gate_rejected(self):
        self.routes["/pulls/155"]["merge_commit_sha"] = self.c["source"]
        with self.assertRaisesRegex(RuntimeError, "integration mismatch: 155"):
            d.check_refs(self.gate, 156, HEAD, self.c)

    def test_wrong_historical_tree_rejected(self):
        self.routes["/git/commits/" + d.OLD_GATE_SHA]["tree"]["sha"] = "0" * 40
        with self.assertRaisesRegex(RuntimeError, "Original delivery tree mismatch"):
            d.check_refs(self.gate, 156, HEAD, self.c)

    def test_prior_gate_must_not_have_published(self):
        class Api:
            def call(self, *_):
                return {"total_count": 1, "workflow_runs": [{"id": d.OLD_PLAN_RUN}]}
        with patch.object(d.pre, "jobs", return_value={"publish": {"conclusion": "skipped"}}):
            d.prior_gate_unused(Api())
        with patch.object(d.pre, "jobs", return_value={"publish": {"conclusion": "failure"}}):
            with self.assertRaisesRegex(RuntimeError, "Original publication already attempted"):
                d.prior_gate_unused(Api())

    def test_prior_gate_missing_history_fails_closed(self):
        class Api:
            def call(self, *_):
                return {"total_count": 0, "workflow_runs": []}
        with self.assertRaisesRegex(RuntimeError, "Incomplete original delivery history"):
            d.prior_gate_unused(Api())

    def test_scope_accepts_only_four_modified_files(self):
        outputs = {
            ("rev-parse", "HEAD"): HEAD,
            ("rev-list", "--parents", "-n", "1", HEAD): HEAD + " " + d.DEVELOP_SHA,
            ("rev-list", "--parents", "-n", "1", d.DEVELOP_SHA): d.DEVELOP_SHA + " " + self.c["source"],
            ("rev-parse", d.DEVELOP_SHA + "^{tree}"): d.DEVELOP_TREE,
            ("rev-parse", "HEAD:portable-next"): self.c["builderTree"],
            ("diff", "--name-status", "--no-renames", d.DEVELOP_SHA, HEAD): "\n".join("M\t" + p for p in d.FILES),
            ("status", "--porcelain", "--untracked-files=no"): "",
        }
        with patch.object(d.pre, "git", side_effect=lambda _, *args: outputs[args]):
            d.scope(None, HEAD, self.c)
            outputs[("diff", "--name-status", "--no-renames", d.DEVELOP_SHA, HEAD)] += "\nM\tportable-next/Cargo.toml"
            with self.assertRaisesRegex(RuntimeError, "Delivery-only scope mismatch"):
                d.scope(None, HEAD, self.c)


class OneShotTests(unittest.TestCase):
    def test_failed_evidence_upload_does_not_authorize_rollback(self):
        class Api:
            def rollback(self, *_):
                raise AssertionError("rollback must not be called")
        steps = [{"name": "One authorized transaction, rollback on failure", "conclusion": "success"}]
        with patch.object(d, "proof_run", return_value={"status": "completed", "conclusion": "failure"}):
            with patch.object(d.pre, "jobs", return_value={"publish": {"conclusion": "failure", "steps": steps}}):
                with self.assertRaisesRegex(RuntimeError, "not failed evidence upload"):
                    d.recover(Api(), {}, HEAD, 88)

    def test_prior_publication_attempt_blocks_new_attempt(self):
        class Api:
            def call(self, *_):
                return {"total_count": 2, "workflow_runs": [{"id": 88}, {"id": 89}]}
        with patch.object(d.pre, "jobs", return_value={"publish": {"conclusion": "failure"}}):
            with self.assertRaisesRegex(RuntimeError, "already attempted"):
                d.publish_once(Api(), HEAD, 89)
        with patch.object(d.pre, "jobs", return_value={"publish": {"conclusion": "skipped"}}):
            d.publish_once(Api(), HEAD, 89)


if __name__ == "__main__":
    unittest.main(verbosity=2)
