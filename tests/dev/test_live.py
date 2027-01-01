"""Адреса и выбор доверенного инструмента для локального запуска."""

import io
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/dev"))
from live import Blocked, Session, forward, viewer


class ViewerTests(unittest.TestCase):
    def test_only_local_session_address_opens_once(self):
        for url in ["http://127.0.0.1:3219/", "http://127.0.0.1:4000/" + "f" * 32 + "/"]:
            with patch("live.webbrowser.open_new_tab") as op, patch("sys.stdout", new=io.StringIO()):
                forward(["https://example.com/", "http://127.0.0.1:1/other", "DEV · " + url, url], True)
                op.assert_called_once_with(url)
                forward([url], False)
                op.assert_called_once()

    def test_never_launch_from_monitored_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            session = Session(Path(tmp).resolve()/"session", "drmLLMstudio")
            with self.assertRaisesRegex(Blocked, "разных папках"):
                viewer(session, session.source)

    def test_select_trusted_viewer(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            session = Session(root/"session", "drmBuildManager")
            self.assertEqual(Path(viewer(session, None)[1]).name, "builder_ui.mjs")
            studio = root/"trusted"
            for name in ("dev/live.mjs", "node_modules/esbuild/package.json"):
                file = studio/"apps/desktop"/name
                file.parent.mkdir(parents=True)
                file.touch()
            session = Session(root/"studio", "drmLLMstudio")
            self.assertEqual(viewer(session, studio)[1:],
                             [str(studio/"apps/desktop/dev/live.mjs"), "--session", str(session.root)])


if __name__ == "__main__":
    unittest.main()
