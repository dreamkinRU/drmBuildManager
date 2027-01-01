"""Локальная проверка получения DEV без GitHub и сборки продукта."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/dev"))
from live_source import Blocked, PROJECTS, Session  # noqa: E402


def git(repo, *args):
    return subprocess.check_output(
        ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
         "-c", "commit.gpgsign=false", *args], cwd=repo, text=True,
    ).strip()


class LiveSourceTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.origin = self.root / "fixture"
        self.origin.mkdir()
        git(self.origin, "init", "-q", "--template=", "-b", "develop")
        (self.origin / ".gitignore").write_text("*.tmp\n")
        self.start = self.commit("first")
        fake = patch.dict(PROJECTS, {"drmLLMstudio": self.origin.as_uri()})
        fake.start()
        self.addCleanup(fake.stop)
        self.session = Session(self.root / "dev", "drmLLMstudio")

    def commit(self, value):
        (self.origin / "file.txt").write_text(value)
        git(self.origin, "add", ".")
        git(self.origin, "commit", "-qm", value)
        return git(self.origin, "rev-parse", "HEAD")

    def test_limited_history_and_updates(self):
        s = self.session
        latest = self.commit("updates")
        self.assertEqual(s.refresh(), latest)
        self.assertEqual(git(s.source, "rev-list", "--count", "HEAD"), "1")
        self.commit("extra")
        another = self.commit("final")
        self.assertEqual(s.refresh(), another)
        self.assertEqual(git(s.source, "rev-list", "--count", "HEAD"), "3")

    def test_changed_marker_and_existing_invalid_branch(self):
        s = self.session
        s.refresh()
        info = json.loads(s.marker.read_text())
        info["branch"] = "feature/../invalid"
        s.marker.write_text(json.dumps(info))
        with self.assertRaises(Blocked):
            Session(s.root, s.project, info["branch"]).refresh()

    def test_unavailable_ref_can_be_retried(self):
        s = Session(self.session.root, self.session.project, "feature/new")
        with self.assertRaises(Blocked):
            s.refresh()
        self.assertEqual(json.loads(s.marker.read_text())["state"], "initializing")
        git(self.origin, "branch", "feature/new")
        self.assertEqual(s.refresh(), self.start)

    def test_nested_checkout_and_hidden_changes(self):
        s = self.session
        s.refresh()
        with self.assertRaises(Blocked):
            Session(s.source / "child", s.project).refresh()
        self.assertFalse((s.source / "child").exists())
        git(s.source, "update-index", "--assume-unchanged", "file.txt")
        (s.source / "file.txt").write_text("hidden")
        with self.assertRaises(Blocked):
            s.refresh()

    def test_create_noop_fast_forward_and_ready(self):
        s = self.session
        self.assertEqual(s.refresh(), self.start)
        before = s.marker.stat().st_mtime_ns
        self.assertEqual(s.refresh(), self.start)
        self.assertEqual(s.marker.stat().st_mtime_ns, before)
        new = self.commit("second")
        self.assertEqual(s.refresh(), new)
        self.assertEqual((s.source / "file.txt").read_text(), "second")
        info = json.loads(s.marker.read_text())
        self.assertEqual((info["state"], info["sha"], info["branch"]), ("ready", new, "develop"))
        self.assertEqual(git(self.origin, "status", "--porcelain"), "")

    def test_no_reuse_of_unrelated_folder(self):
        s = Session(self.origin, "drmLLMstudio")
        with self.assertRaises(Blocked):
            s.refresh()
        self.assertEqual(git(self.origin, "status", "--porcelain"), "")

    def test_dirty_and_ignored_are_preserved(self):
        s = self.session
        s.refresh()
        self.commit("second")
        for name in ("extra.tmp", "untracked.txt", "file.txt"):
            path = s.source / name
            path.write_text("owner")
            with self.assertRaises(Blocked):
                s.refresh()
            self.assertEqual(path.read_text(), "owner")
            if name != "file.txt":
                path.unlink()
        git(s.source, "add", "file.txt")
        with self.assertRaises(Blocked):
            s.refresh()
        self.assertEqual(git(s.source, "rev-parse", "HEAD"), self.start)

    def test_changed_origin_or_head_is_blocked(self):
        s = self.session
        s.refresh()
        git(s.source, "switch", "-qc", "moved")
        with self.assertRaises(Blocked):
            s.refresh()
        git(s.source, "switch", "-q", "--detach")
        git(s.source, "remote", "set-url", "origin", self.root.as_uri())
        with self.assertRaises(Blocked):
            s.refresh()

    def test_no_overwriting_branch_or_project(self):
        s = self.session
        s.refresh()
        git(self.origin, "switch", "-qc", "feature/voice")
        new = self.commit("agent")
        with self.assertRaises(Blocked):
            Session(s.root, s.project, "feature/voice").refresh()
        with self.assertRaises(Blocked):
            Session(s.root, "drmBuildManager").refresh()
        feature = Session(self.root / "other", s.project, "feature/voice")
        self.assertEqual(feature.refresh(), new)
        self.assertEqual(s.refresh(), self.start)

    def test_invalid_ref(self):
        for ref in ("main", "release/foo", "feature/x..y", "feature/s:ref", "feature/.config"):
            with self.assertRaises(Blocked):
                Session(self.root / "dev", "drmLLMstudio", ref).refresh()

    def test_rewrite_is_rejected(self):
        s = self.session
        s.refresh()
        old = self.commit("second")
        s.refresh()
        git(self.origin, "switch", "-q", "--detach", self.start)
        other = self.commit("other")
        git(self.origin, "update-ref", "refs/heads/develop", other, old)
        with self.assertRaises(Blocked):
            s.refresh()
        self.assertEqual((s.source / "file.txt").read_text(), "second")

    def test_lock_and_failed_switch(self):
        s = self.session
        s.refresh()
        lock = s.root / "update.lock"
        lock.touch()
        with self.assertRaises(FileExistsError):
            s.refresh()
        self.assertTrue(lock.exists())
        lock.unlink()
        self.commit("second")
        original = s.git

        def fail_switch(*args):
            if args[0] == "switch":
                raise Blocked("Ошибка переключения")
            return original(*args)

        with patch.object(s, "git", fail_switch), self.assertRaises(Blocked):
            s.refresh()
        self.assertEqual(json.loads(s.marker.read_text())["state"], "updating")
        with self.assertRaises(Blocked):
            s.refresh()


if __name__ == "__main__":
    unittest.main()
