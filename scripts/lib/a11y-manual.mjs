/**
 * CA-08: manual screen-reader pass (VoiceOver on macOS, NVDA on Windows).
 * The script lives in docs/dev/screen-reader/script.json; this module turns
 * it into a checklist and a results sheet per OS, checks a filled sheet,
 * drafts one issue per finding and writes the result into the Results table
 * of docs/dev/accessibility.md.
 */
import { parseCsv, toCsv } from "./i18n-review.mjs";

export const OSES = { macos: "macOS", windows: "Windows" };
export const RESULTS = ["pass", "fail", "na"];
export const SEVERITIES = ["critical", "serious", "moderate", "minor"];
export const RESULT_COLUMNS = [
  "id",
  "screen",
  "task",
  "expect",
  "result",
  "severity",
  "notes",
];

function reader(script, os) {
  const r = script.readers[os];
  if (!r) throw new Error(`os must be one of ${Object.keys(OSES).join(", ")}`);
  return r;
}

/** Every check for `os`, standard checks expanded, `{list}` filled in. */
export function expandChecks(script, os) {
  const r = reader(script, os);
  const fill = (s) => String(s ?? "").replaceAll("{list}", r.list);
  const out = [];
  for (const screen of script.screens) {
    const checks = [
      ...(screen.standard ? script.standardChecks : []),
      ...(screen.checks ?? []),
    ];
    for (const c of checks) {
      out.push({
        id: `${screen.id}.${c.id}`,
        screen: screen.title,
        flow: c.flow ?? null,
        task:
          fill(c.task) +
          (screen.standard && c.id === "primary" && screen.notes
            ? ` ${screen.notes}`
            : ""),
        expect: fill(c.expect),
      });
    }
  }
  return out;
}

/** Markdown checklist for one OS. */
export function renderChecklist(script, os) {
  const r = reader(script, os);
  const lines = [
    `# Screen-reader pass: ${OSES[os]} + ${r.name}`,
    "",
    `Generated from docs/dev/screen-reader/script.json by \`node scripts/a11y-manual.mjs checklist --os ${os}\`.`,
    "",
    `* Start: ${r.start}`,
    `* Next item: ${r.next} · Activate: ${r.activate} · Lists: ${r.list}`,
    `* Record each check in the results sheet (\`node scripts/a11y-manual.mjs template --os ${os}\`): result pass / fail / na; for fail a severity (critical: blocks the task; serious: task possible only with great effort or sighted help; moderate: confusing or slow; minor: polish) and what was announced.`,
    "",
  ];
  let current = null;
  for (const c of expandChecks(script, os)) {
    if (c.screen !== current) {
      current = c.screen;
      const screen = script.screens.find((s) => s.title === current);
      if (lines[lines.length - 1] !== "") lines.push("");
      lines.push(`## ${current}`, "");
      if (screen?.setup) lines.push(`_Setup: ${screen.setup}_`, "");
    }
    lines.push(
      `- [ ] **${c.id}**${c.flow ? ` (flow: ${c.flow})` : ""}: ${c.task}`,
    );
    lines.push(`  - Expect: ${c.expect}`);
  }
  return lines.join("\n") + "\n";
}

/** Empty results sheet (CSV) for one OS. */
export function resultsTemplate(script, os) {
  const rows = expandChecks(script, os).map((c) => ({
    id: c.id,
    screen: c.screen,
    task: c.task,
    expect: c.expect,
    result: "",
    severity: "",
    notes: "",
  }));
  return toCsv(rows, RESULT_COLUMNS);
}

/** Parse a filled sheet. */
export function parseResults(text) {
  return parseCsv(text, ["id", "result"]);
}

/** Check a filled sheet against the script. */
export function evaluateResults(rows, script, os) {
  const checks = expandChecks(script, os);
  const byId = new Map(rows.map((r) => [r.id?.trim(), r]));
  const errors = [];
  const findings = [];
  const summary = { total: checks.length, pass: 0, fail: 0, na: 0 };
  for (const c of checks) {
    const row = byId.get(c.id);
    const result = row?.result?.trim().toLowerCase() ?? "";
    if (!RESULTS.includes(result)) {
      errors.push(
        `${c.id}: result must be pass, fail or na (got "${row?.result ?? ""}")`,
      );
      continue;
    }
    summary[result]++;
    if (result === "fail") {
      const severity = row.severity?.trim().toLowerCase() ?? "";
      if (!SEVERITIES.includes(severity)) {
        errors.push(
          `${c.id}: a failed check needs a severity (${SEVERITIES.join(", ")})`,
        );
        continue;
      }
      if (!row.notes?.trim()) {
        errors.push(`${c.id}: describe what was announced in notes`);
        continue;
      }
      findings.push({ ...c, severity, notes: row.notes.trim() });
    }
  }
  for (const id of byId.keys()) {
    if (id && !checks.some((c) => c.id === id))
      errors.push(`${id}: not a check of this script`);
  }
  return { errors, summary, findings };
}

/** One issue per finding. */
export function issueDraft(finding, { os, readerName, version, tester }) {
  return {
    title: `a11y (${readerName}): ${finding.screen} — ${finding.id}`,
    labels: ["accessibility", `a11y:${finding.severity}`],
    body: [
      `Found in the manual screen-reader pass (CA-08) by @${tester}.`,
      "",
      `- OS / screen reader: ${OSES[os]} + ${readerName}`,
      `- Version: ${version}`,
      `- Severity: **${finding.severity}**`,
      "",
      `**Task:** ${finding.task}`,
      "",
      `**Expected:** ${finding.expect}`,
      "",
      `**Actual:** ${finding.notes}`,
      "",
      "Fix, add an axe or component test where possible (docs/dev/accessibility.md), and re-check with the screen reader.",
    ].join("\n"),
  };
}

/** Results-table row text for an OS. */
export function resultsRow({
  os,
  readerName,
  date,
  version,
  tester,
  summary,
  findings,
  issueRefs = [],
}) {
  const bySeverity = SEVERITIES.map((s) => [
    s,
    findings.filter((f) => f.severity === s).length,
  ]).filter(([, n]) => n);
  const severe = findings.filter(
    (f) => f.severity === "critical" || f.severity === "serious",
  ).length;
  const detail = bySeverity.length
    ? bySeverity.map(([s, n]) => `${n} ${s}`).join(", ")
    : "no findings";
  const refs = issueRefs.length ? `; issues ${issueRefs.join(", ")}` : "";
  const verdict = severe
    ? `**${severe} serious or critical finding(s) open**`
    : "no serious findings";
  return `| ${date} | ${version} | ${OSES[os]} | ${readerName} (@${tester}) | ${summary.pass}/${summary.total - summary.na} pass (${summary.na} n/a); ${detail}; ${verdict}${refs} |`;
}

/** Replace the Results row of `os` in accessibility.md. */
export function updateResultsTable(text, os, row) {
  const label = OSES[os];
  const lines = text.split("\n");
  const start = lines.findIndex((l) => /^## Results\s*$/.test(l));
  if (start < 0)
    throw new Error("accessibility.md has no '## Results' section");
  const idx = lines.findIndex(
    (l, i) =>
      i > start && l.startsWith("|") && l.split("|")[3]?.trim() === label,
  );
  if (idx < 0) throw new Error(`no Results row for ${label}`);
  lines[idx] = row;
  return lines.join("\n");
}
