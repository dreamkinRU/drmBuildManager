import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";

// Read-only analysis of a locally supplied Builder DEV event log.
// Never copy raw lines, paths, tokens, endpoint URLs, device labels or messages.
const MAX_BYTES = 1024 * 1024;
const STAGES = [
  "command", "session", "revision", "worktree", "supervisor",
  "endpoint", "bundle", "metadataRevision", "metadataApplied",
];

function seconds(time) {
  const match = /^(\d{2}):(\d{2}):(\d{2})$/.exec(time);
  if (!match) return null;
  const [h, m, s] = match.slice(1).map(Number);
  return h < 24 && m < 60 && s < 60 ? h * 3600 + m * 60 + s : null;
}

function reportedMilliseconds(message, label) {
  const match = message.match(label);
  if (!match) return null;
  const value = Number(match[1]);
  return Number.isSafeInteger(value) && value >= 0 && value <= 600000 ? value : null;
}

export function analyzeDevA1Timeline(log) {
  if (typeof log !== "string" || Buffer.byteLength(log, "utf8") > MAX_BYTES) {
    throw new Error("DEV log is missing or exceeds 1 MiB");
  }
  let found = false;
  let points = Object.create(null);
  let reported = Object.create(null);
  let revisionSha = null;
  let metadataSha = null;
  let lastSecond = null;
  let dayOffset = 0;
  let ignored = 0;
  let sessionMarkerCount = 0;
  let revisionMarkerCount = 0;
  let conflictingSessionEvents = false;

  for (const line of log.split(/\r?\n/)) {
    const match = /^\[(\d{2}:\d{2}:\d{2})\] (.*)$/.exec(line);
    if (!match) { ignored++; continue; }
    const clock = seconds(match[1]);
    if (clock === null) { ignored++; continue; }
    if (lastSecond !== null && clock < lastSecond) {
      if (lastSecond - clock > 43200) dayOffset += 86400;
      else { ignored++; continue; } // out-of-order within the same day
    }
    lastSecond = clock;
    const at = dayOffset + clock;
    const message = match[2];

    if (/^DEV команда принята(?:[\s;·]|$)/.test(message)) {
      // The newest command starts an independent timeline; do not combine sessions.
      found = true;
      points = Object.create(null);
      reported = Object.create(null);
      revisionSha = metadataSha = null;
      sessionMarkerCount = 0;
      revisionMarkerCount = 0;
      conflictingSessionEvents = false;
      points.command = at;
      reported.commandAcceptedMs = reportedMilliseconds(message, /за\s+(\d+)\s*мс/);
      continue;
    }
    if (!found) { ignored++; continue; }
    let stage = null;
    if (/^DEV info: Изолированная сессия(?:[\s;·]|$)/.test(message)) stage = "session";
    else if (/^DEV revision: [a-f0-9]{40} · metadata\b/.test(message)) {
      stage = "metadataRevision";
      metadataSha = /^DEV revision: ([a-f0-9]{40})/.exec(message)[1];
      reported.metadataReportedMs = reportedMilliseconds(message, /·\s*(\d+)\s*мс/);
    } else if (/^DEV revision: [a-f0-9]{40} · studio-native-pending\b/.test(message)) {
      stage = "revision";
      revisionSha = /^DEV revision: ([a-f0-9]{40})/.exec(message)[1];
      reported.revisionReportedMs = reportedMilliseconds(message, /·\s*(\d+)\s*мс/);
    } else if (/^DEV studio: Studio native worktree опубликован(?:[\s;·]|$)/.test(message)) stage = "worktree";
    else if (/^DEV recovery: Studio A1 supervisor запущен(?:[\s;·]|$)/.test(message)) stage = "supervisor";
    else if (/^DEV studio: Studio loopback endpoint готов(?:[\s;·]|$)/.test(message)) stage = "endpoint";
    else if (/^DEV studio-output: DEV\b/.test(message) && /\bbuild=\d+ms\b/.test(message)) {
      stage = "bundle";
      reported.studioBuildReportedMs = reportedMilliseconds(message, /\bbuild=(\d+)ms\b/);
    } else if (/^DEV studio: Studio metadata получена(?:[\s;·]|$)/.test(message)) stage = "metadataApplied";

    if (stage === "session") {
      sessionMarkerCount++;
      if (sessionMarkerCount > 1) conflictingSessionEvents = true;
    }
    if (stage === "revision") {
      revisionMarkerCount++;
      if (revisionMarkerCount > 1) conflictingSessionEvents = true;
    }
    if (stage && points[stage] === undefined) points[stage] = at;
  }

  const gap = (from, to) => points[from] !== undefined && points[to] !== undefined &&
    points[to] >= points[from] ? (points[to] - points[from]) * 1000 : null;
  const intervals = {
    commandToSessionMs: gap("command", "session"),
    sessionToRevisionMs: gap("session", "revision"),
    revisionToEndpointMs: gap("revision", "endpoint"),
    endpointToBundleMs: gap("endpoint", "bundle"),
    bundleToMetadataMs: gap("bundle", "metadataApplied"),
    commandToBundleMs: gap("command", "bundle"),
  };
  if (conflictingSessionEvents) {
    // Interleaved sessions cannot be disambiguated without copying private
    // session identifiers. Fail closed instead of inventing an association.
    for (const key of Object.keys(intervals)) intervals[key] = null;
  }
  return {
    schema: "dbm-dev-a1-timeline-v1",
    evidence: "LOCAL_LOG_ONLY",
    productAcceptance: "NOT_RUN",
    physicalAcceptance: "NOT_RUN",
    latestCommandFound: found,
    sessionAmbiguous: conflictingSessionEvents,
    revisionSha: conflictingSessionEvents ? null : revisionSha,
    metadataSha: conflictingSessionEvents ? null : metadataSha,
    stagesObserved: STAGES.filter(stage => points[stage] !== undefined),
    timestampPrecisionMs: 1000,
    intervals,
    reportedDurations: {
      commandAcceptedMs: reported.commandAcceptedMs ?? null,
      revisionReportedMs: reported.revisionReportedMs ?? null,
      studioBuildReportedMs: reported.studioBuildReportedMs ?? null,
      metadataReportedMs: reported.metadataReportedMs ?? null,
    },
    notes: [
      "Event intervals use whole-second log timestamps; they are not precise stopwatch measurements.",
      "Reported operation durations and timestamp intervals overlap and must not be summed.",
      "Studio build= includes post-build validation/publication; it is not isolated esbuild time.",
      "Missing events or OS microphone popups cannot be inferred from this log.",
      "Multiple session/revision markers within one command are ambiguous; intervals are null.",
    ],
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    if (process.argv.length !== 3) throw new Error("Expected one local log file");
    const log = await readFile(process.argv[2], "utf8");
    process.stdout.write(JSON.stringify(analyzeDevA1Timeline(log), null, 2) + "\n");
  } catch {
    // Deliberately omit the file name and raw error; local paths can be private.
    process.stderr.write("DEV timeline: input missing, malformed, or exceeds size limit\n");
    process.exitCode = 2;
  }
}
