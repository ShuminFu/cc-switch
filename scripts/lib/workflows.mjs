/**
 * CA-03: just enough of a GitHub Actions workflow reader to answer "which
 * jobs exist, what are their check names, what do they need, can they be
 * started by hand, and are pull requests path-filtered" for the files in
 * .github/workflows (2-space indented, as this repository writes them).
 * No YAML dependency on purpose: the scripts run with plain `node`.
 */
import fs from "node:fs";
import path from "node:path";

const unquote = (v) => v.trim().replace(/^(["'])(.*)\1$/, "$2");

function parseList(value, following) {
  const v = value.trim();
  if (v.startsWith("[")) {
    return v
      .slice(1, v.lastIndexOf("]"))
      .split(",")
      .map(unquote)
      .filter(Boolean);
  }
  if (v) return [unquote(v)];
  const out = [];
  for (const line of following) {
    const m = /^\s+-\s+(.*)$/.exec(line);
    if (!m) break;
    out.push(unquote(m[1]));
  }
  return out;
}

/** Parse one workflow's text. */
export function parseWorkflow(text, file = "") {
  const lines = text.split(/\r?\n/);
  const wf = {
    file,
    name: "",
    triggers: [],
    pullRequestPaths: false,
    jobs: {},
  };
  let section = null;
  let trigger = null;
  let job = null;
  lines.forEach((line, i) => {
    if (/^\s*#/.test(line) || !line.trim()) return;
    const top = /^([\w-]+):\s*(.*)$/.exec(line);
    if (top) {
      section = top[1];
      if (section === "name") wf.name = unquote(top[2]);
      if (section === "on" && top[2]) {
        wf.triggers.push(...parseList(top[2], []));
      }
      job = null;
      return;
    }
    if (section === "on") {
      const t = /^ {2}([\w-]+):/.exec(line);
      if (t) {
        trigger = t[1];
        wf.triggers.push(trigger);
        return;
      }
      if (trigger === "pull_request" && /^ {4}paths(-ignore)?:/.test(line)) {
        wf.pullRequestPaths = true;
      }
      return;
    }
    if (section !== "jobs") return;
    const j = /^ {2}([\w-]+):\s*$/.exec(line);
    if (j) {
      job = { id: j[1], name: j[1], needs: [], if: null, matrixOs: [] };
      wf.jobs[job.id] = job;
      return;
    }
    if (!job) return;
    const kv = /^ {4}(name|needs|if|runs-on):\s*(.*)$/.exec(line);
    if (kv) {
      if (kv[1] === "name") job.name = unquote(kv[2]);
      if (kv[1] === "needs") job.needs = parseList(kv[2], lines.slice(i + 1));
      if (kv[1] === "if") job.if = kv[2].trim();
      if (kv[1] === "runs-on") job.runsOn = unquote(kv[2]);
      return;
    }
    const os =
      /^ {10}- os:\s*(.+)$/.exec(line) ?? /^ {12}os:\s*(.+)$/.exec(line);
    if (os) job.matrixOs.push(unquote(os[1]));
  });
  return wf;
}

/** Every workflow in `dir`, keyed by file name. */
export function readWorkflows(dir) {
  const out = {};
  for (const f of fs.readdirSync(dir).sort()) {
    if (!/\.ya?ml$/.test(f)) continue;
    out[f] = parseWorkflow(fs.readFileSync(path.join(dir, f), "utf8"), f);
  }
  return out;
}
