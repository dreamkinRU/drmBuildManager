import test from "node:test";
import assert from "node:assert/strict";
import { analyzeDevA1Timeline } from "./dev-a1-timeline.mjs";

const A = "a".repeat(40);
const B = "b".repeat(40);
const physical = [
  "[20:11:02] DEV команда принята за 4 мс · develop",
  "[20:11:04] DEV info: Изолированная сессия · C:\\Users\\private\\Desktop\\sessions\\sensitive",
  `[20:11:09] DEV revision: ${A} · studio-native-pending · develop · 4710 мс`,
  "[20:11:09] DEV studio: Studio native worktree опубликован; A1 выполняет addressed build и безопасный restart · 4917 мс",
  "[20:11:09] DEV recovery: Studio A1 supervisor запущен без компиляции Rust",
  "[20:11:23] DEV studio: Studio loopback endpoint готов; URL показан только в локальном snapshot",
  "[20:11:39] DEV studio-output: DEV develop · aaaaaaaa build=23618ms",
  `[20:12:10] DEV revision: ${B} · metadata · develop · 5040 мс`,
  "[20:12:10] DEV studio: Studio metadata получена; опубликованная A1 generation и compilation counters не изменены · 5040 мс",
  "[20:12:11] token=SECRET_DEVICE_NAME; microphone: PRIVATE DEVICE ID",
].join("\n");

test("реальный формат Builder DEV: интервалы, отдельно вложенные длительности, без секретов", () => {
  const result = analyzeDevA1Timeline(physical);
  assert.equal(result.latestCommandFound, true);
  assert.equal(result.revisionSha, A);
  assert.equal(result.metadataSha, B);
  assert.deepEqual(result.intervals, {
    commandToSessionMs: 2000,
    sessionToRevisionMs: 5000,
    revisionToEndpointMs: 14000,
    endpointToBundleMs: 16000,
    bundleToMetadataMs: 31000,
    commandToBundleMs: 37000,
  });
  assert.deepEqual(result.reportedDurations, {
    commandAcceptedMs: 4, revisionReportedMs: 4710,
    studioBuildReportedMs: 23618, metadataReportedMs: 5040,
  });
  assert.equal(result.physicalAcceptance, "NOT_RUN");
  assert.doesNotMatch(JSON.stringify(result), /PRIVATE|SECRET|Users|C:\\\\|DEVICE_NAME/);
  assert.match(result.notes.join(" "), /not isolated esbuild/);
});

test("новая DEV команда создаёт независимую сессию и неизвестные интервалы остаются null", () => {
  const log = physical + "\n" + [
    "[21:00:00] DEV команда принята за 2 мс · develop",
    "[21:00:02] DEV studio: Studio loopback endpoint готов",
  ].join("\n");
  const result = analyzeDevA1Timeline(log);
  assert.deepEqual(result.stagesObserved, ["command", "endpoint"]);
  assert.equal(result.revisionSha, null);
  assert.equal(result.reportedDurations.studioBuildReportedMs, null);
  assert.equal(result.intervals.commandToBundleMs, null);
});

test("переход через полночь, пропуски и неполные строки без выдуманных замеров", () => {
  const result = analyzeDevA1Timeline([
    "[23:59:58] DEV команда принята за 2 мс",
    "[23:59:59] DEV info: Изолированная сессия · /private/source",
    "[00:00:04] DEV studio: Studio loopback endpoint готов",
    "[99:99:99] DEV studio-output: DEV develop · aaaaaaaa build=123ms",
    "DEV revision: " + A,
  ].join("\n"));
  assert.equal(result.intervals.commandToSessionMs, 1000);
  assert.equal(result.intervals.revisionToEndpointMs, null);
  assert.equal(result.reportedDurations.studioBuildReportedMs, null);
});

test("ограничение входа и отказ от частных полей неизвестного формата", () => {
  assert.throws(() => analyzeDevA1Timeline(null), /missing/);
  assert.throws(() => analyzeDevA1Timeline("x".repeat(1024 * 1024 + 1)), /exceeds/);
  const x = analyzeDevA1Timeline("[13:00:00] private=token-and-path");
  assert.equal(x.latestCommandFound, false);
  assert.deepEqual(x.stagesObserved, []);
  assert.doesNotMatch(JSON.stringify(x), /token-and-path/);
});

test("перемешанные DEV-сессии не получают выдуманную длительность", () => {
  const log = [
    "[10:00:00] DEV команда принята за 1 мс",
    "[10:00:01] DEV info: Изолированная сессия · C:\\Users\\A",
    `[10:00:02] DEV revision: ${A} · studio-native-pending · develop · 200 мс`,
    "[10:00:03] DEV info: Изолированная сессия · C:\\Users\\B",
    `[10:00:04] DEV revision: ${B} · studio-native-pending · develop · 200 мс`,
    "[10:00:05] DEV studio: Studio loopback endpoint готов",
    "[10:00:06] DEV studio-output: DEV develop · bbbbbbbb build=400ms",
  ].join("\\n");
  const result = analyzeDevA1Timeline(log);
  assert.equal(result.sessionAmbiguous, true);
  assert.equal(result.revisionSha, null);
  assert.equal(result.metadataSha, null);
  assert.ok(Object.values(result.intervals).every(value => value === null));
  assert.doesNotMatch(JSON.stringify(result), /Users|\\\\A|\\\\B/);
});
