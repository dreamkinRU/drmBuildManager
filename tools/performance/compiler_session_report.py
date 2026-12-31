"""Aggregate isolated Builder sccache sessions, not the default CI server."""
import argparse
import json
from pathlib import Path
import re
import sys
import unittest

LINE = re.compile(r'^\[info\] \[step (\d+)\] Compiler cache: (.*)$')
COUNTER = re.compile(r'^(.+?)\s+([0-9]+)\s*$')
FIELDS = {
    "Compile requests": "requests",
    "Compile requests executed": "executed",
    "Cache hits": "hits",
    "Cache misses": "misses",
    "Cache hits (C/C++)": "cpp_hits",
    "Cache misses (C/C++)": "cpp_misses",
    "Cache hits (Rust)": "rust_hits",
    "Cache misses (Rust)": "rust_misses",
    "Non-cacheable compilations": "non_cacheable",
    "Non-cacheable calls": "non_cacheable_calls",
}
REQUIRED = {"requests", "executed", "hits", "misses"}


def summarize(text):
    sessions = []
    missing = []
    current = None
    active = any(line.startswith("[info] [step ") and "DBM compiler cache active:" in line
                 for line in text.splitlines())
    for line in text.splitlines():
        match = LINE.fullmatch(line)
        if not match:
            continue
        step, message = int(match[1]), match[2]
        if message.startswith("no live server"):
            missing.append(step)
            current = None
            continue
        parsed = COUNTER.fullmatch(message)
        if not parsed or parsed[1] not in FIELDS:
            continue
        key = FIELDS[parsed[1]]
        if key == "requests":
            current = {"step": step, "session": len(sessions) + 1}
            sessions.append(current)
        if current is None or current["step"] != step or key in current:
            raise ValueError(f"Unpaired compiler statistic at step {step}: {message}")
        current[key] = int(parsed[2])
    for row in sessions:
        if not REQUIRED <= row.keys():
            raise ValueError(f"Incomplete compiler statistics: {row}")
        if row["hits"] + row["misses"] > row["executed"] or row["executed"] > row["requests"]:
            raise ValueError(f"Inconsistent compiler statistics: {row}")
        for kind in ("hits", "misses"):
            known = sum(row.get(f"{lang}_{kind}", 0) for lang in ("cpp", "rust"))
            if known > row[kind]:
                raise ValueError(f"Language totals exceed {kind}: {row}")
            # Omitted language counters are zero only in a fully accounted
            # bucket. Otherwise distinguish unknown/other from a measured zero.
            for lang in ("cpp", "rust"):
                row.setdefault(f"{lang}_{kind}", 0 if known == row[kind] else None)
            row[f"unattributed_{kind}"] = row[kind] - known
    def aggregate(key):
        values = [row.get(key) for row in sessions]
        return sum(values) if values and all(value is not None for value in values) else None
    totals = {key: aggregate(key) for key in FIELDS.values()}
    totals.update({f"unattributed_{kind}": aggregate(f"unattributed_{kind}") for kind in ("hits", "misses")})
    rate = totals["hits"] + totals["misses"] if sessions else 0
    return {"active": active, "sessions": sessions, "missing_stats_steps": missing,
            "totals": totals, "hit_rate": totals["hits"] / rate if rate else None}


def verify_build(text):
    """Cold compiler work OR measured zero C++ objects; never missing evidence."""
    report = summarize(text)
    if not report["active"] or not report["sessions"]:
        raise ValueError("Isolated compiler cache not measured")
    if "Compiler cache: linked worker copied and SHA-256 verified" not in text:
        raise ValueError("Isolated worker output not verified")
    totals = report["totals"]
    cpp = totals["cpp_hits"], totals["cpp_misses"]
    rust = totals["rust_hits"], totals["rust_misses"]
    if None in (*cpp, *rust) or totals["unattributed_hits"] or totals["unattributed_misses"]:
        raise ValueError("Compiler language counts are not attributable")
    # sccache may execute zero compiler requests when Ninja has an intact
    # target. Require explicit object accounting, not an absent counter.
    ninja = [int(n) for n in re.findall(
        r"^\[ninja\] \[step \d+\] Ninja · новых или обновлённых объектов: (\d+) · записей после сборки: [1-9]\d*",
        text, re.MULTILINE)]
    if not sum(cpp) and not (ninja and all(n == 0 for n in ninja)):
        raise ValueError("No measured C++ requests or verified zero Ninja objects")
    # Rust can be Fresh or execute an uncached binary/link operation.
    # Record separately; this is not evidence of a Rust cache hit.
    if not sum(rust):
        fresh = re.search(r"^\[log\] \[step \d+\] +Fresh ", text, re.MULTILINE)
        compiling = re.search(r"^\[log\] \[step \d+\] +Compiling ", text, re.MULTILINE)
        uncached_rust = re.search(r"^\[info\] \[step \d+\] Compiler cache: crate-type(?: \([^)]*\))? +[1-9]\d*", text, re.MULTILINE)
        if not fresh or totals["non_cacheable_calls"] is None or (compiling and not uncached_rust):
            raise ValueError("No measured Rust requests or Cargo freshness/uncached Rust evidence")
    report["ninja_objects"] = ninja
    report["cpp_mode"] = "compiler-requests" if sum(cpp) else "zero-objects"
    report["rust_mode"] = "compiler-requests" if sum(rust) else "cargo-fresh-or-uncached"
    return report


class Tests(unittest.TestCase):
    @staticmethod
    def session(step, rows):
        return "\n".join(f"[info] [step {step}] Compiler cache: {k}   {v}" for k, v in rows)

    def test_multiple_sessions_and_retry(self):
        rows = [("Compile requests", 10), ("Compile requests executed", 9),
                ("Cache hits", 3), ("Cache hits (Rust)", 3),
                ("Cache misses", 6), ("Cache misses (C/C++)", 6)]
        log = self.session(5, rows) + "\n" + self.session(5, rows)
        report = summarize(log)
        self.assertEqual(len(report["sessions"]), 2)
        self.assertEqual(report["totals"]["requests"], 20)
        self.assertEqual(report["totals"]["rust_hits"], 6)
        self.assertEqual(report["totals"]["cpp_misses"], 12)
        self.assertEqual(report["totals"]["cpp_hits"], 0)

    def test_default_server_and_missing(self):
        report = summarize("Compile requests 0\n[info] [step 7] Compiler cache: no live server (no measured compiler requests)")
        self.assertIsNone(report["totals"]["requests"])
        self.assertEqual(report["missing_stats_steps"], [7])

    def test_incomplete(self):
        with self.assertRaises(ValueError):
            summarize(self.session(5, [("Compile requests", 7), ("Cache hits", 3)]))

    def test_unknown_language(self):
        report = summarize(self.session(5, [("Compile requests", 3), ("Compile requests executed", 3),
                                             ("Cache hits", 3), ("Cache misses", 0)]))
        self.assertIsNone(report["totals"]["cpp_hits"])
        self.assertEqual(report["totals"]["unattributed_hits"], 3)

    def test_no_stats_is_not_zero(self):
        self.assertIsNone(summarize("")["totals"]["hits"])
        zero = "\n".join([
            "[info] [step 0] DBM compiler cache active: test",
            self.session(5, [("Compile requests", 3), ("Compile requests executed", 0),
                             ("Cache hits", 0), ("Cache misses", 0),
                             ("Non-cacheable calls", 3)]),
            "[info] [step 5] Compiler cache: linked worker copied and SHA-256 verified",
            "[ninja] [step 5] Ninja · новых или обновлённых объектов: 0 · записей после сборки: 286",
            "[log] [step 11]        Fresh example v1.0.0",
        ])
        self.assertEqual(verify_build(zero)["cpp_mode"], "zero-objects")
        for bad in (zero.replace("объектов: 0", "объектов: 1"),
                    zero.replace("SHA-256 verified", "missing"),
                    zero.replace("DBM compiler cache active:", "missing")):
            with self.assertRaises(ValueError):
                verify_build(bad)


    def test_invalid_totals(self):
        with self.assertRaises(ValueError):
            summarize(self.session(5, [("Compile requests", 1), ("Compile requests executed", 1),
                                       ("Cache hits", 1), ("Cache misses", 1)]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--verify-build", type=Path)
    parser.add_argument("--first", type=Path)
    parser.add_argument("--repeat", type=Path)
    parser.add_argument("--benchmark", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.self_test:
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(Tests)
        return 0 if unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful() else 1
    if args.verify_build:
        print(json.dumps(verify_build(args.verify_build.read_text(encoding="utf-8-sig")), indent=2))
        return 0
    if not all((args.first, args.repeat, args.benchmark, args.output)):
        parser.error("first, repeat, benchmark and output are required")
    result = {name: verify_build(path.read_text(encoding="utf-8-sig"))
              for name, path in (("first", args.first), ("repeat", args.repeat))}
    result["benchmark"] = json.loads(args.benchmark.read_text(encoding="utf-8-sig"))
    result["schema"] = 1
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
