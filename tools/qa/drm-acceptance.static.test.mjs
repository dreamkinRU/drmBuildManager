import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const scriptUrl = new URL("./drm-acceptance.ps1", import.meta.url);
const bytes = readFileSync(scriptUrl);
const source = bytes.toString("utf8");
const documentation = readFileSync(new URL("../../docs/qa/DEV_RC_ACCEPTANCE.md", import.meta.url), "utf8");
const review = readFileSync(new URL("../../docs/qa/DEV_RC_REVIEW.md", import.meta.url), "utf8");

const gateIds = [
  "baseline-speed",
  "worktree-isolation",
  "cache-preservation",
  "ui-update",
  "state-preservation",
  "failure-recovery",
  "branch-switching",
  "zero-compilation",
  "windows-rx-acceptance",
  "independent-review"
];

test("PowerShell script имеет UTF-8 BOM для Windows PowerShell 5.1", () => {
  assert.deepEqual([...bytes.subarray(0, 3)], [0xef, 0xbb, 0xbf]);
});

test("В сценарии нет синтаксиса PowerShell 7", () => {
  const forbidden = [
    /\?\?/,
    /&&/,
    /\|\|/,
    /\?\./,
    /\?\s*:/,
    /#requires\s+-Version\s+(?:[6-9]|\d{2})/i,
    /-AsHashtable/,
    /ForEach-Object\s+-Parallel/i
  ];
  for (const pattern of forbidden) {
    assert.doesNotMatch(source, pattern, String(pattern));
  }
});

test("Нет неоднозначных переменных, return и значений hash literal", () => {
  assert.ok(source.includes("#Requires -Version 5.1"));
  assert.doesNotMatch(source, /\$ [A-Za-z]/);
  assert.doesNotMatch(source, /return (?:Get|Invoke|Resolve|New)-/);
  assert.doesNotMatch(source, /^[ \t]+[A-Za-z][A-Za-z0-9]* = (?:Get|Invoke|Resolve|New)-/m);
});

test("Режимы разделены, а продуктовая приёмка всегда остаётся NOT_RUN", () => {
  assert.match(source, /\[switch\]\$SelfTest/);
  assert.match(source, /\[switch\]\$PhysicalPreflight/);
  assert.match(source, /productAcceptance = 'NOT_RUN'/);
  assert.match(source, /physicalAcceptance = 'NOT_RUN'/);
  assert.match(source, /if \(\$OwnerCommand -cne 'Готовим релиз'\)/);
  assert.match(source, /exit 2/);
  assert.match(source, /SelfTest and PhysicalPreflight are mutually exclusive/);
});

test("Сценарий не запускает продукт, компиляторы, сеть или публикацию", () => {
  const executableLines = source.split("\n").filter(line => !line.includes("$entry -match"));
  const executableSource = executableLines.join("\n");
  const forbidden = [
    /Invoke-WebRequest/,
    /Invoke-RestMethod/,
    /Start-Process/,
    /\bcargo\b/i,
    /\bnpm\b/i,
    /\bcmake\b/i,
    /\bmsbuild\b/i,
    /\brustc\b/i,
    /\bcl\.exe\b/i,
    /Set-ItemProperty/,
    /Remove-Item\s+Env:/,
    /gh\s+(?:release|pr\s+merge)/
  ];
  for (const pattern of forbidden) {
    assert.doesNotMatch(executableSource, pattern, String(pattern));
  }
});

test("PhysicalPreflight содержит только read-only проверки", () => {
  const start = source.indexOf("function Invoke-PhysicalPreflight");
  const end = source.indexOf("$mode = 'PLAN'");
  assert.ok(start >= 0 && end > start);
  const preflight = source.slice(start, end);
  assert.doesNotMatch(preflight, /Invoke-Git\s/);
  assert.doesNotMatch(preflight, /Write-AtomicText/);
  assert.doesNotMatch(preflight, /Copy-Item/);
  assert.doesNotMatch(preflight, /Remove-Item/);
  assert.doesNotMatch(preflight, /Start-Process/);
  assert.match(preflight, /Get-TreeSnapshot/);
  assert.match(preflight, /Get-ArtifactIdentity/);
  assert.match(preflight, /Get-RepositoryIdentity/);
  assert.match(preflight, /windows10/);
  assert.match(preflight, /rx7800xt/);
});

test("Удаление разрешено только для проверенного временного fixture", () => {
  assert.equal((source.match(/Remove-Item/g) || []).length, 1);
  assert.equal((source.match(/\[IO\.File\]::Delete/g) || []).length, 1);
  assert.match(source, /function Remove-Fixture/);
  assert.match(source, /fixture-owner\.json/);
  assert.match(source, /Fixture cleanup is restricted to the temporary root/);
  assert.match(source, /Fixture owner marker mismatch/);
  assert.match(source, /ReparsePoint/);
  assert.match(source, /OutputDirectory must be outside Builder and Studio checkouts/);
});

test("Все десять продуктовых gates имеют независимые критерии доказательств", () => {
  for (const id of gateIds) {
    assert.ok(source.includes(`id = '${id}'`), id);
    assert.ok(documentation.includes(id), id);
  }
  assert.match(source, /requiredEvidence = \$definition\['evidence'\]/);
  assert.match(source, /status = 'NOT_RUN'/);
});

test("Fixture PASS и продуктовый PASS хранятся в разных полях", () => {
  assert.match(source, /fixtureResults/);
  assert.match(source, /productGates/);
  assert.match(source, /Synthetic fixtures only; not product performance/);
  assert.match(source, /No product operation was executed between these snapshots/);
  assert.match(documentation, /Fixture PASS не закрывает продуктовый gate/);
});

test("Baseline содержит повторы, длительности и медиану", () => {
  assert.match(source, /\[ValidateRange\(1, 10\)\]\[int\]\$Repeat = 3/);
  assert.match(source, /\[Diagnostics\.Stopwatch\]::StartNew/);
  assert.match(source, /durationMs/);
  assert.match(source, /medianMs/);
  assert.match(source, /minMs/);
  assert.match(source, /maxMs/);
  assert.match(source, /function Get-Median/);
});

test("Инструкция требует Windows 10, RX 7800 XT и точную owner-команду", () => {
  assert.match(documentation, /Windows 10 x64/);
  assert.match(documentation, /RX 7800 XT/);
  assert.match(documentation, /Готовим релиз/);
  assert.match(documentation, /NOT_RUN/);
  assert.match(documentation, /powershell -NoProfile -File tools\/qa\/drm-acceptance\.ps1/);
  assert.match(documentation, /PhysicalPreflight/);
  assert.match(documentation, /не запускает EXE/);
});

test("REVIEW содержит machine-readable ownership и известные пробелы", () => {
  for (const field of ["task_id", "worker_id", "base_sha", "head_sha", "changed_paths", "commands", "results", "known_gaps", "ownership_check"]) {
    assert.ok(review.includes(`\"${field}\"`), field);
  }
  assert.match(review, /REVIEW/);
  assert.match(review, /NOT_RUN/);
  assert.match(review, /WORKER-A4-34de59d4/);
});

test("В исходниках и отчётах нет sandbox-путей или токенов", () => {
  const combined = source + "\n" + documentation + "\n" + review;
  assert.doesNotMatch(combined, /\/workspace/);
  assert.doesNotMatch(combined, /ghp_[A-Za-z0-9]/);
  assert.doesNotMatch(combined, /GITHUB_TOKEN/);
  assert.doesNotMatch(combined, /API_KEY/);
});
