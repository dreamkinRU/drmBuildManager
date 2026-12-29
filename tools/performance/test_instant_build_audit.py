"""Synthetic fixture tests of the read-only parser, not Builder performance tests."""
import json
from pathlib import Path
import tempfile
import unittest

import instant_build_audit as audit

EXE_SHA = "a" * 64
VERSION = "0.1.27"

def analyze(*args):
    return audit.analyze(*args, expected_version=VERSION, expected_sha=EXE_SHA)


class AuditTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.first = self.run_fixture(100, 123, 1230)
        self.second = self.run_fixture(200, 123, 1180)

    def run_fixture(self, timestamp, pid, total):
        run_id = f"{timestamp}-{pid}"
        log = self.root / f"build-{run_id}.log"
        manifest = {
            "schemaVersion": 1, "runId": run_id, "status": "PASS", "error": None,
            "log": "C:\\fixture\\logs\\" + log.name,
            "source": {"workspace": "C:\\fixture", "origin": "fixture", "branch": "main",
                       "sha": "a" * 40, "dirty": False},
            "profile": {"id": "drmllmstudio", "sha256": "b" * 64},
            "steps": [{"status": "CACHED", "durationMs": 0} for _ in range(12)],
            "artifacts": [{"path": f"C:\\fixture\\output-{i}.exe", "bytes": 100 + i,
                           "sha256": str(i + 1) * 64} for i in range(3)],
            "toolVersionsStatus": "RECORDED", "toolVersions": ["fixture only"],
        }
        lines = [f"[info] [step 0] Builder v{VERSION} · PID {pid} · EXE SHA-256 {EXE_SHA}",
                 "[info] [step 0] MSVC: in-process activation cache hit; compiler and SDK validation follows"]
        for tool, ms in {"cargo": [30, 40], "rustc": [50], "git": [60], "node": [70],
                         "npm.cmd": [270], "python": [110], "cmake": [100], "ninja": [80]}.items():
            lines.extend(f"[timing] [step 0] Performance: toolchain probe {tool} {v} ms" for v in ms)
        lines.extend(f"[timing] [step 0] Performance: toolchain hash {tool} {ms} ms"
                     for tool, ms in {"msvc": 90, "glslc": 70, "libclang": 200}.items())
        timing = {key: 10 for key in audit.SIMPLE_TIMINGS}
        timing.update(toolchainPreparationMs=200, toolchainVerificationMs=450, completeProfileMs=total)
        lines.extend(f"[timing] [step 0] Performance: {label} {timing[key]} ms"
                     for key, label in audit.SIMPLE_TIMINGS.items())
        for component, numbers in audit.GROUP_STEPS.items():
            lines.append(f"[timing] [step {numbers[0]}] Performance: component {component} cache decision 20 ms; hit=true")
            lines.extend(f"[cached] [step {n}] {component}: SHA входов и результатов совпали" for n in numbers)
        lines.extend(["[timing] [step 12] Все шаги профиля: 100 мс",
                      "[info] [step 12] Запущен C:\\fixture\\output.exe"])
        log.write_text("\n".join(lines) + "\n", encoding="utf-8")
        log.with_suffix(".manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        return log

    def change_manifest(self, change):
        path = self.second.with_suffix(".manifest.json")
        data = json.loads(path.read_text(encoding="utf-8"))
        change(data)
        path.write_text(json.dumps(data), encoding="utf-8")

    def change_log(self, before, after):
        log = self.second.read_text(encoding="utf-8")
        self.assertIn(before, log)
        self.second.write_text(log.replace(before, after), encoding="utf-8")

    def test_comparable_and_overlapping_timings(self):
        report = analyze(self.first, self.second, [1700, 1600])
        self.assertEqual(report["status"], "COMPARABLE_WARM_LOGS")
        self.assertEqual(report["secondMinusFirstMs"]["completeProfileMs"], -50)
        self.assertEqual(report["runs"][1]["remainingTo1000Ms"], 180)
        self.assertEqual(report["runs"][0]["criticalPathCandidatesMs"]["nodeThenLongestFanoutMs"], 340)
        self.assertEqual(report["runs"][0]["criticalPathCandidatesMs"]["rustSequentialMs"], 120)
        self.assertTrue(report["runs"][0]["msvcWarmActivationCacheHit"])
        self.assertFalse(report["bothWarmProfilesAtMost1000Ms"])
        self.assertEqual(report["ownerReportedClickToLaunchMs"], [1700, 1600])

    def test_wrong_exe_rejected(self):
        self.change_log(EXE_SHA, "f" * 64)
        with self.assertRaisesRegex(ValueError, "Not the published"):
            analyze(self.first, self.second)

    def test_different_source_rejected(self):
        self.change_manifest(lambda data: data["source"].update(sha="c" * 40))
        with self.assertRaisesRegex(ValueError, "changed"):
            analyze(self.first, self.second)

    def test_changed_profile_rejected(self):
        self.change_manifest(lambda data: data["profile"].update(sha256="c" * 64))
        with self.assertRaisesRegex(ValueError, "changed"):
            analyze(self.first, self.second)

    def test_changed_tool_version_rejected(self):
        self.change_manifest(lambda data: data.update(toolVersions=["different"]))
        with self.assertRaisesRegex(ValueError, "changed"):
            analyze(self.first, self.second)

    def test_changed_output_rejected(self):
        self.change_manifest(lambda data: data["artifacts"][0].update(sha256="c" * 64))
        with self.assertRaisesRegex(ValueError, "changed"):
            analyze(self.first, self.second)

    def test_explicit_production_only_skip(self):
        for log in (self.first,self.second):
            path = log.with_suffix(".manifest.json")
            data = json.loads(path.read_text(encoding="utf-8-sig"))
            data["steps"][9].update(status="SKIPPED",productionOnly=True,executable="cargo",args=["test"])
            path.write_text(json.dumps(data),encoding="utf-8")
            text = log.read_text(encoding="utf-8-sig")
            log.write_text(text.replace("[cached] [step 10] desktop: SHA входов и результатов совпали",
                                        "[skipped] [step 10] Fast: тестовый шаг не выполнялся"),encoding="utf-8")
        analyze(self.first, self.second)

    def test_skipped_step_rejected(self):
        self.change_manifest(lambda data: data["steps"][9].update(status="SKIPPED"))
        with self.assertRaisesRegex(ValueError, "12 CACHED"):
            analyze(self.first, self.second)

    def test_missing_sha_log_rejected(self):
        self.change_log("SHA входов и результатов совпали", "not verified")
        with self.assertRaisesRegex(ValueError, "12 SHA"):
            analyze(self.first, self.second)

    def test_failed_launch_rejected(self):
        self.change_log("Запущен C:", "Launch rejected: C:")
        with self.assertRaisesRegex(ValueError, "launch command"):
            analyze(self.first, self.second)

    def test_fixture_zero_verification_rejected(self):
        self.change_log("toolchain verification 450 ms", "toolchain verification 0 ms")
        with self.assertRaisesRegex(ValueError, "Fixture"):
            analyze(self.first, self.second)

    def test_intervening_log_rejected(self):
        (self.root / "build-150-999.log").write_text("intervening", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "intervening"):
            analyze(self.first, self.second)

    def test_reverse_order_rejected(self):
        with self.assertRaisesRegex(ValueError, "chronological"):
            analyze(self.second, self.first)

    def test_other_pid_rejected(self):
        other = self.run_fixture(300, 555, 1180)
        with self.assertRaisesRegex(ValueError, "same Builder PID"):
            analyze(self.second, other)

    def test_cold_activation_rejected(self):
        self.change_log("in-process activation cache hit", "in-process activation cache empty")
        with self.assertRaisesRegex(ValueError, "not a verified in-process warm"):
            analyze(self.first, self.second)

    def test_manifest_log_mismatch_rejected(self):
        self.change_manifest(lambda data: data.update(log="other.log"))
        with self.assertRaisesRegex(ValueError, "Manifest log filename"):
            analyze(self.first, self.second)

    def test_missing_hash_rejected(self):
        self.change_log("toolchain hash libclang 200 ms", "toolchain hash other 200 ms")
        with self.assertRaisesRegex(ValueError, "mandatory"):
            analyze(self.first, self.second)


if __name__ == "__main__":
    unittest.main()
