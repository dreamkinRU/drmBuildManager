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

    def convert_to_release_profile(self, log_path, total=1499):
        source_sha = "a65e58277d190c470e196ac12db78b3e630fcf2b"
        mp = log_path.with_suffix(".manifest.json")
        data = json.loads(mp.read_text(encoding="utf-8"))
        data["source"]["sha"] = source_sha
        data["profile"]["id"] = "drmllmstudio-release-" + source_sha
        data["steps"] = [
            {"component": component, "status": "SKIPPED" if n == 13 else "CACHED",
             "durationMs": 0, "productionOnly": n == 13,
             "executable": "cargo" if n == 13 else "", "args": ["test"] if n == 13 else []}
            for component, numbers in audit.GROUP_038.items() for n in numbers]
        pin = json.loads((Path(__file__).resolve().parents[1] / "modular" / "studio-stable-038.json").read_text())["assets"]
        data["artifacts"] = [
            {"path": "C:\\fixture\\target\\dbm-stable-038\\candidate\\" + name,
             "bytes": spec["size"], "sha256": spec["sha256"]} for name, spec in pin.items()]
        data["artifacts"].append({"path": "C:\\fixture\\target\\dbm-stable-038\\candidate\\drmLLMstudio.exe",
                                  "bytes": 100, "sha256": "c" * 64})
        mp.write_text(json.dumps(data), encoding="utf-8")
        lines = log_path.read_text(encoding="utf-8").splitlines()
        lines = [line for line in lines if not any(x in line for x in ("component ", "[cached]", "Все шаги профиля:",
                 "Запущен ", "toolchain hash glslc ", "toolchain hash libclang ", "Performance: complete profile "))]
        lines.extend(["[timing] [step 0] Performance: toolchain node fanout 280 ms",
                      f"[timing] [step 0] Performance: complete profile {total} ms"])
        for component, numbers in audit.GROUP_038.items():
            lines.append(f"[timing] [step {numbers[0]}] Performance: component {component} cache decision 20 ms; hit=true")
            for n in numbers:
                lines.append("[skipped] [step 13] Fast: тестовый шаг не выполнялся" if n == 13 else
                             f"[cached] [step {n}] {component}: SHA входов и результатов совпали")
        lines.extend(["[timing] [step 15] Все шаги профиля: 100 мс",
                      "[info] [step 15] Запущен C:\\fixture\\target\\dbm-stable-038\\candidate\\drmLLMstudio.exe"])
        log_path.write_text("\n".join(lines) + "\n", encoding="utf-8")

    def test_current_release_profile_and_1500_target(self):
        self.convert_to_release_profile(self.first, 1500)
        self.convert_to_release_profile(self.second, 1499)
        report = analyze(self.first, self.second)
        self.assertTrue(report["bothWarmProfilesAtMost1500Ms"])
        self.assertEqual(report["runs"][0]["verifiedCacheSteps"], 14)
        self.assertEqual(report["runs"][0]["outputReceipts"], 8)
        self.assertEqual(report["runs"][1]["criticalPathCandidatesMs"]["nodeFanoutMeasuredMs"], 280)

    def test_current_release_profile_1501_is_not_target_met(self):
        self.convert_to_release_profile(self.first, 1500)
        self.convert_to_release_profile(self.second, 1501)
        self.assertFalse(analyze(self.first, self.second)["bothWarmProfilesAtMost1500Ms"])

    def test_current_profile_rejects_runtime_tamper(self):
        self.convert_to_release_profile(self.first)
        self.convert_to_release_profile(self.second)
        self.change_manifest(lambda data: data["artifacts"][0].update(sha256="f" * 64))
        with self.assertRaisesRegex(ValueError, "differs from pin"):
            analyze(self.first, self.second)

    def test_current_profile_rejects_foreign_path(self):
        self.convert_to_release_profile(self.first)
        self.convert_to_release_profile(self.second)
        self.change_manifest(lambda data: data["artifacts"][0].update(path="D:\\foreign\\ggml.dll"))
        with self.assertRaisesRegex(ValueError, "outside source workspace"):
            analyze(self.first, self.second)

    def test_current_profile_rejects_wrong_source_id(self):
        self.convert_to_release_profile(self.first)
        self.convert_to_release_profile(self.second)
        self.change_manifest(lambda data: data["source"].update(sha="c" * 40))
        with self.assertRaisesRegex(ValueError, "Unsupported Studio profile"):
            analyze(self.first, self.second)

    def test_current_profile_rejects_missing_production_skip(self):
        self.convert_to_release_profile(self.first)
        self.convert_to_release_profile(self.second)
        self.change_manifest(lambda data: data["steps"][12].update(productionOnly=False))
        with self.assertRaisesRegex(ValueError, "Missing Production-only proof"):
            analyze(self.first, self.second)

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
