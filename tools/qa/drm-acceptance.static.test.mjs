import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const scriptUrl = new URL("./drm-acceptance.ps1", import.meta.url);
const bytes = readFileSync(scriptUrl);
const source = bytes.toString("utf8");
const documentation = readFileSync(new URL("../../docs/qa/DEV_RC_ACCEPTANCE.md", import.meta.url), "utf8");
const review = readFileSync(new URL("../../docs/qa/DEV_RC_REVIEW.md", import.meta.url), "utf8");
const protocol = readFileSync(new URL("../../TEAM_PROTOCOL.md", import.meta.url), "utf8");
const agents = readFileSync(new URL("../../AGENTS.md", import.meta.url), "utf8");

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

function section(start, end) {
  const from = source.indexOf(start);
  const to = source.indexOf(end, from + start.length);
  assert.ok(from >= 0 && to > from, `${start} .. ${end}`);
  return source.slice(from, to);
}

test("PowerShell script имеет UTF-8 BOM для Windows PowerShell 5.1", () => {
  assert.deepEqual([...bytes.subarray(0, 3)], [0xef, 0xbb, 0xbf]);
  assert.ok(source.includes("#Requires -Version 5.1"));
});

test("В сценарии нет синтаксиса PowerShell 7", () => {
  const syntaxSource = source.split("\n").map(line => line.replace(/'(?:''|[^'])*'/g, "''")).join("\n");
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
    assert.doesNotMatch(syntaxSource, pattern, String(pattern));
  }
});

test("Нет неоднозначных переменных, return и значений hash literal", () => {
  assert.doesNotMatch(source, /\$ [A-Za-z]/);
  assert.doesNotMatch(source, /return (?:Get|Invoke|Resolve|New)-/);
  assert.doesNotMatch(source, /^[ \t]+[A-Za-z][A-Za-z0-9]* = (?:Get|Invoke|Resolve|New)-/m);
});

test("Режимы и классы доказательств разделены", () => {
  assert.match(source, /\[switch\]\$SelfTest/);
  assert.match(source, /\[switch\]\$PhysicalPreflight/);
  assert.match(source, /productAcceptance = 'NOT_RUN'/);
  assert.match(source, /physicalAcceptance = 'NOT_RUN'/);
  assert.match(source, /results = \[ordered\]@\{ real = @\(\); synthetic = @\(\); physical = @\(\) \}/);
  assert.match(source, /\$evidenceClass = 'SYNTHETIC'/);
  assert.match(source, /\$evidenceClass = 'REAL'/);
  assert.match(source, /\$report\['results'\]\['synthetic'\] = \$runs/);
  assert.match(source, /\$report\['results'\]\['real'\]/);
  assert.doesNotMatch(source, /fixtureResults/);
  assert.match(source, /if \(\$OwnerCommand -cne 'Готовим релиз'\)/);
  assert.match(source, /exit 2/);
});

test("Сценарий не запускает продукт, компиляторы, сеть или публикацию", () => {
  const forbidden = [
    /Invoke-WebRequest/,
    /Invoke-RestMethod/,
    /Start-Process/,
    /^\s*&?\s*cargo(?:\.exe)?\s+(?:build|check|test|run)/im,
    /^\s*&?\s*npm(?:\.exe)?\s+run\s+(?:build|compile)/im,
    /^\s*&?\s*cmake(?:\.exe)?\s+.*--build/im,
    /^\s*&?\s*msbuild(?:\.exe)?\s+/im,
    /^\s*&?\s*rustc(?:\.exe)?\s+(?!-vV|--version)/im,
    /^\s*&?\s*cl\.exe\s+/im,
    /Set-ItemProperty/,
    /Remove-Item\s+Env:/,
    /gh\s+(?:release|pr\s+merge)/
  ];
  for (const pattern of forbidden) {
    assert.doesNotMatch(source, pattern, String(pattern));
  }
});

test("PhysicalPreflight содержит только read-only проверки и REAL inventory", () => {
  const preflight = section("function Invoke-PhysicalPreflight", "$mode = 'PLAN'");
  assert.doesNotMatch(preflight, /Invoke-Git\s/);
  assert.doesNotMatch(preflight, /Write-AtomicText/);
  assert.doesNotMatch(preflight, /Copy-Item/);
  assert.doesNotMatch(preflight, /Remove-Item/);
  assert.doesNotMatch(preflight, /Start-Process/);
  assert.doesNotMatch(preflight, /Restore-BackupFile/);
  assert.match(preflight, /Get-TreeSnapshot/);
  assert.match(preflight, /Get-ArtifactIdentity/);
  assert.match(preflight, /Get-RepositoryIdentity/);
  assert.match(preflight, /Assert-DataRootIsolation/);
  assert.match(preflight, /windows10/);
  assert.match(preflight, /rx7800xt/);
  assert.match(preflight, /evidenceClass = 'REAL'/);
  assert.match(preflight, /physicalAcceptance = 'NOT_RUN'/);
});

test("Удаление ограничено owned fixture и проверенным reparse cleanup", () => {
  assert.equal((source.match(/Remove-Item -LiteralPath \$root -Recurse -Force/g) || []).length, 1);
  assert.ok((source.match(/\[IO\.File\]::Delete/g) || []).length >= 2);
  assert.match(source, /function Remove-OwnedDirectoryReparsePoint/);
  assert.match(source, /\[IO\.Directory\]::Delete\(\$item\.FullName\)/);
  assert.match(source, /Owned reparse fixture escapes its fixture root/);
  assert.match(source, /\$backup = \$Destination \+ '\.backup-'/);
  assert.match(source, /Assert-NoReparsePointsInExistingAncestors \$backup 'Atomic backup file'/);
  assert.match(source, /fixture-owner\.json/);
  assert.match(source, /Fixture cleanup is restricted to the temporary root/);
  assert.match(source, /Fixture owner marker mismatch/);
  assert.match(source, /OutputDirectory must be outside Builder and Studio checkouts/);
});

test("Output guard проверяет ancestors и ProtectedPath до и после New-Item", () => {
  const guard = section("function Assert-OutputDirectory", "function Invoke-FixtureCase");
  assert.match(guard, /Assert-NoReparsePointsInExistingAncestors \$full 'OutputDirectory'/);
  assert.match(guard, /foreach \(\$protected in @\(\$ProtectedPaths\)\)/);
  assert.match(guard, /Assert-NoReparsePointsInExistingAncestors \$protectedFull 'ProtectedPath'/);
  assert.match(guard, /OutputDirectory must not overlap ProtectedPath/);
  assert.ok(guard.includes("$roots['scriptRoot']"));
  assert.ok(guard.includes("$outputProtectedPaths = @($ProtectedPath) + @($DevDataPath, $StableDataPath, $SessionRoot)"));
  assert.match(guard, /Assert-OutputDirectory \$OutputDirectory \$outputProtectedPaths\s+New-Item[\s\S]+Assert-OutputDirectory \$OutputDirectory \$outputProtectedPaths/);
});

test("Remove-Fixture проверяет root, marker и всё дерево перед recursive removal", () => {
  const removal = section("function Remove-Fixture", "function New-DirectoryReparsePoint");
  const deleteIndex = removal.indexOf("Remove-Item -LiteralPath $root -Recurse -Force");
  assert.ok(deleteIndex > 0);
  for (const check of ["Assert-NoReparsePointsInTree $root 'Fixture root'", "Assert-NotReparsePoint $markerPath 'Fixture marker'"]) {
    const index = removal.lastIndexOf(check);
    assert.ok(index >= 0 && index < deleteIndex, check);
  }
  assert.match(removal, /Fixture root must be a directory/);
});

test("Snapshot обходит каталоги вручную и не следует по вложенным reparse point", () => {
  const snapshot = section("function Get-TreeSnapshot", "function Get-SnapshotDigest");
  assert.doesNotMatch(snapshot, /Get-ChildItem[^\n]*-Recurse/);
  assert.match(snapshot, /New-Object System\.Collections\.Stack/);
  assert.match(snapshot, /Assert-NotReparsePoint \$child\.FullName 'Snapshot path'/);
  assert.match(snapshot, /\$pending\.Push\(\$file\.FullName\)/);
  assert.match(source, /function Assert-NoReparsePointsInTree/);
  assert.match(source, /nestedSnapshotReparseRejected = \$true/);
});

test("Reparse fixtures разделяют Junction и SymbolicLink coverage", () => {
  assert.match(source, /Invoke-FixtureCase 'reparse-guards' 'worktree-isolation'/);
  assert.match(source, /New-Item -ItemType Junction/);
  assert.match(source, /New-Item -ItemType SymbolicLink/);
  assert.match(source, /-Kind SymbolicLink/);
  assert.match(source, /ancestorReparseRejected = \$true/);
  assert.match(source, /protectedPathOverlapRejected = \$true/);
  assert.match(source, /fixtureRootReparseRejected = \$true/);
  assert.match(source, /fixtureMarkerReparseRejected = \$true/);
  assert.match(source, /junctionStatus = \$junctionStatus/);
  assert.match(source, /symbolicLinkStatus = \$symbolicLinkStatus/);
  assert.match(source, /platformCoverage = \$platformCoverage/);
  assert.match(source, /retired-marker-fixture/);
});

test("DEV и Stable data roots имеют overlap, escape и reparse regressions", () => {
  assert.match(source, /function Assert-DataRootIsolation/);
  assert.match(source, /DEV and Stable data roots must not overlap/);
  assert.match(source, /DEV session must remain inside the DEV data root/);
  assert.match(source, /Invoke-FixtureCase 'dev-stable-isolation' 'state-preservation'/);
  assert.match(source, /overlapRejected = \$true/);
  assert.match(source, /sessionEscapeRejected = \$true/);
  assert.match(source, /appdataReparseRejected = \$true/);
  assert.match(source, /\[string\]\$DevDataPath/);
  assert.match(source, /\[string\]\$StableDataPath/);
  assert.match(source, /\[string\]\$SessionRoot/);
});

test("A1 synthetic contract сохраняет pending revision до verified binary и health ack", () => {
  assert.match(source, /function Complete-SyntheticCoreRestart/);
  assert.match(source, /function Assert-EndpointIdentity/);
  assert.match(source, /Invoke-FixtureCase 'a1-restart-contract' 'failure-recovery'/);
  assert.match(source, /unexpectedExitPreserved = \$true/);
  assert.match(source, /staleBinaryRejected = \$true/);
  assert.match(source, /healthAckRequired = \$true/);
  assert.match(source, /endpointMismatchRejected = \$true/);
  assert.match(source, /SYNTHETIC_ONLY_NOT_A1_PRODUCT_TEST/);
  assert.match(documentation, /A1-RESTART-PENDING/);
  assert.match(documentation, /A1-ENDPOINT-EXACT/);
  assert.match(documentation, /A1-APPDATA-REPARSE/);
});

test("A2 synthetic digest отделяет provenance от фактических build inputs", () => {
  assert.match(source, /function Get-CoreBuildInputDigest/);
  assert.match(source, /toolchain = \$Toolchain/);
  assert.match(source, /target = \$Target/);
  assert.match(source, /recipeSha256 = \$RecipeSha256/);
  assert.match(source, /Invoke-FixtureCase 'a2-build-input-contract' 'zero-compilation'/);
  assert.match(source, /metadataOnlyDigestStable = \$true/);
  assert.match(source, /frontendChangeRejected = \$true/);
  assert.match(source, /recipeChangeRejected = \$true/);
  assert.match(source, /targetChangeRejected = \$true/);
  assert.match(source, /toolchainChangeRejected = \$true/);
  assert.match(source, /SYNTHETIC_ONLY_NOT_A2_PRODUCT_TEST/);
  assert.match(documentation, /A2-CORE-INPUT-DIGEST/);
  assert.match(documentation, /A2-UI-NO-CORE/);
  assert.match(documentation, /A2-STUDIO-ORIGIN/);
});

test("A3 synthetic contract покрывает integrated SHA и недоверенные evidence", () => {
  assert.doesNotMatch(source, /\$(pull|evidence)\.Clone\(/);
  assert.match(source, /\$candidate = Copy-ContractFields \$evidence/);
  assert.match(source, /function Assert-IntegratedRevisionContract/);
  assert.match(source, /function Assert-PhysicalEvidenceContract/);
  assert.match(source, /Invoke-FixtureCase 'a3-release-contract' 'independent-review'/);
  assert.match(source, /mergeContractAccepted = \$true/);
  assert.match(source, /squashContractAccepted = \$true/);
  assert.match(source, /staleIntegratedReviewRejected = \$true/);
  assert.match(source, /negativeEvidenceCases = \$negative\.Count/);
  assert.match(source, /trustedApiVerification = 'NOT_RUN'/);
  assert.match(source, /SYNTHETIC_ONLY_NOT_A3_PRODUCT_TEST/);
  assert.match(documentation, /A3-INTEGRATED-SHA/);
  assert.match(documentation, /A3-EVIDENCE-AUTHORSHIP/);
  assert.match(documentation, /A3-PR-PERMISSION/);
});

test("Compilation audit имеет positive, negative и UNKNOWN cases", () => {
  assert.match(source, /function Test-CompilationCommand/);
  assert.match(source, /function Get-CompilationAudit/);
  assert.match(source, /negativeDetectorCases = \$negative\.Count/);
  assert.match(source, /safeDetectorCases = \$safe\.Count/);
  assert.match(source, /missingCounterIsUnknown = \$true/);
  assert.match(source, /Assert-Equal 'UNKNOWN' \$unknownAudit\['status'\]/);
  assert.match(source, /Assert-Equal 'FAIL' \$failedAudit\['status'\]/);
  assert.match(source, /observedCompilationCount = \$observed/);
});

test("Recovery инжектирует отказ и проверяет partial write, hashes и journal", () => {
  assert.match(source, /function Restore-BackupFile/);
  assert.match(source, /Restore-BackupFile \$backup \$live -InjectFailure/);
  assert.match(source, /faultInjected = \$true/);
  assert.match(source, /partialWriteRecovered = \$true/);
  assert.match(source, /interruptedPayloadPreserved = \$true/);
  assert.match(source, /journalPreserved = \$true/);
  assert.match(source, /Restore-BackupFile \$backup \$live -InjectReadbackMismatch/);
  assert.match(source, /replacementBackupPreserved = \$true/);
  assert.match(source, /\$completed -and \(Test-Path -LiteralPath \$replacementBackup\)/);
  assert.match(source, /Recovery readback hash mismatch/);
});

test("Performance разделяет synthetic durations и будущие physical timestamps", () => {
  assert.match(source, /\[ValidateRange\(1, 10\)\]\[int\]\$Repeat = 3/);
  assert.match(source, /\[Diagnostics\.Stopwatch\]::StartNew/);
  assert.match(source, /function Get-DurationStats/);
  assert.match(source, /synthetic-hot-update/);
  assert.match(source, /synthetic-safe-restart/);
  assert.match(source, /synthetic-failure-recovery/);
  assert.match(source, /productMeasurement = \$false/);
  assert.match(source, /sourceReceivedAt/);
  assert.match(source, /newProcessHealthAckAt/);
  assert.match(source, /stateRestoredAt/);
  assert.match(source, /\$minimum = \$null/);
  assert.match(source, /\$maximum = \$null/);
  assert.match(source, /if \(\$platformCoverage -eq 'BLOCKED'\)[\s\S]+\$report\['status'\] = 'BLOCKED'/);
});

test("Все десять продуктовых gates остаются независимыми и NOT_RUN", () => {
  for (const id of gateIds) {
    assert.ok(source.includes(`id = '${id}'`), id);
    assert.ok(documentation.includes(id), id);
  }
  assert.match(source, /requiredEvidence = \$definition\['evidence'\]/);
  assert.match(source, /status = 'NOT_RUN'/);
});

test("Документация разделяет REAL, SYNTHETIC, PHYSICAL и NOT_RUN", () => {
  assert.match(documentation, /REAL/);
  assert.match(documentation, /SYNTHETIC/);
  assert.match(documentation, /PHYSICAL/);
  assert.match(documentation, /NOT_RUN/);
  assert.match(documentation, /Fixture PASS не закрывает продуктовый gate/);
  assert.match(documentation, /synthetic-hot-update/);
  assert.match(documentation, /synthetic-safe-restart/);
  assert.match(documentation, /trustedApiVerification/);
  assert.match(review, /REAL/);
  assert.match(review, /SYNTHETIC/);
  assert.match(review, /PHYSICAL/);
});

test("Инструкция требует Windows 10, RX 7800 XT, owner-команду и isolated roots", () => {
  assert.match(documentation, /Windows 10 x64/);
  assert.match(documentation, /RX 7800 XT/);
  assert.match(documentation, /Готовим релиз/);
  assert.match(documentation, /powershell -NoProfile -File tools\/qa\/drm-acceptance\.ps1/);
  assert.match(documentation, /PhysicalPreflight/);
  assert.match(documentation, /-DevDataPath/);
  assert.match(documentation, /-StableDataPath/);
  assert.match(documentation, /-SessionRoot/);
  assert.match(documentation, /не запускает EXE/);
});

test("REVIEW содержит machine-readable ownership и текущую сессию", () => {
  for (const field of ["task_id", "worker_id", "base_sha", "head_sha", "changed_paths", "commands", "results", "known_gaps", "ownership_check"]) {
    assert.ok(review.includes(`\"${field}\"`), field);
  }
  assert.match(review, /REVIEW/);
  assert.match(review, /NOT_RUN/);
  assert.match(review, /WORKER-A4-QA-20270101T140155Z/);
  assert.match(review, /46743314d9e85f3c8330440e166225f6cd8be4e3/);
});

test("TEAM_PROTOCOL связывает six PR, Live DEV v2, frozen aggregate и independent integration", () => {
  for (const marker of ["PR #576", "PR #112", "PR #577", "PR #111", "PR #578", "PR #110"]) {
    assert.ok(protocol.includes(marker), marker);
  }
  assert.match(protocol, /dbm-dev-contract-v2/);
  assert.match(protocol, /dbm-dev-running-v1/);
  assert.match(protocol, /drm\.rc-review\.v1/);
  assert.match(protocol, /baseline_manifest_sha256/);
  assert.match(protocol, /unreviewed earlier parent/);
  assert.match(protocol, /protected repository `vars`/);
  assert.match(protocol, /DEV handoff[^\n]+Это не independent approval/);
  assert.match(protocol, /Merge в develop требует независимого review/);
  assert.match(protocol, /R1 остаётся \*\*BLOCKED\*\*/);
  assert.match(agents, /\[TEAM_PROTOCOL\]\(TEAM_PROTOCOL\.md\)/);
});

test("В исходниках и отчётах нет sandbox-путей или токенов", () => {
  const combined = source + "\n" + documentation + "\n" + review + "\n" + protocol + "\n" + agents;
  assert.doesNotMatch(combined, /\/workspace/);
  assert.doesNotMatch(combined, /ghp_[A-Za-z0-9]/);
  assert.doesNotMatch(combined, /GITHUB_TOKEN/);
  assert.doesNotMatch(combined, /API_KEY/);
});


test("SelfDiagnostics не записывает отчёт даже при ошибке", () => {
  assert.match(source, /SelfDiagnostics emits JSON to stdout only[\s\S]+\$artifact = Get-ArtifactIdentity \$BuilderExe/);
  assert.match(source, /\$reportPath = if \(-not \$SelfDiagnostics\) \{ Write-Report \$report \$mode \}/);
});
