/**
 * CA-03: CI jobs that exist in the repository but have never had a green run
 * on GitHub, how to start each one, and the checks branch protection should
 * require once they are green. `scripts/ci-first-runs.mjs` prints the plan,
 * records runs in docs/dev/ci-first-runs.md and applies branch protection;
 * tests/scripts/ciInventory.test.ts keeps this list in step with the
 * workflow files.
 */

/**
 * `workflow`/`jobs` must exist; `legs` are matrix `os` values that must
 * exist on the first job; `run` is the command that starts it.
 */
export const INVENTORY = [
  {
    id: "keychain-linux",
    ticket: "NX-10",
    workflow: "ci.yml",
    jobs: ["keychain-linux"],
    run: "gh workflow run ci.yml --ref main",
    what: "OS keychain round-trip against gnome-keyring (Secret Service)",
  },
  {
    id: "rust-cross-arm64",
    ticket: "PL-11",
    workflow: "ci.yml",
    jobs: ["rust-cross"],
    legs: ["ubuntu-24.04-arm", "windows-11-arm"],
    run: "gh workflow run ci.yml --ref main",
    what: "ARM64 Linux and Windows legs of `Rust checks`",
  },
  {
    id: "ci-build",
    ticket: "QA-07",
    workflow: "ci.yml",
    jobs: ["build"],
    run: "gh workflow run ci.yml --ref main",
    what: "`Build (Linux, no bundle)`: renderer + `tauri build --no-bundle`",
  },
  {
    id: "proxy-image-ci",
    ticket: "MO-02",
    workflow: "ci.yml",
    jobs: ["proxy-image"],
    run: "gh workflow run ci.yml --ref main",
    what: "headless proxy image builds, runs as uid 10001, /health, 401 without key",
  },
  {
    id: "e2e-desktop",
    ticket: "DX-04, AX-02",
    workflow: "e2e-desktop.yml",
    jobs: ["e2e"],
    run: "gh workflow run e2e-desktop.yml --ref main",
    what: "WebdriverIO smoke specs incl. `04-zoom.e2e.ts` at 150 % (screenshots artifact)",
  },
  {
    id: "fuzz",
    ticket: "SR-02",
    workflow: "fuzz.yml",
    jobs: ["fuzz"],
    run: "gh workflow run fuzz.yml --ref main -f seconds=120",
    what: "cargo-fuzz targets sse, deeplink, config_merge (nightly); crash opens an issue",
  },
  {
    id: "bench",
    ticket: "DX-05, QA-07",
    workflow: "bench.yml",
    jobs: ["bench"],
    run: "gh workflow run bench.yml --ref main",
    what: "criterion benches, absolute budgets (src-tauri/benches/budgets.json); the main run stores the baseline",
  },
  {
    id: "soak",
    ticket: "QA-06",
    workflow: "soak.yml",
    jobs: ["soak"],
    run: "gh workflow run soak.yml --ref main -f seconds=120 -f clients=20",
    what: "proxy soak (short run first, then the 10-minute default)",
  },
  {
    id: "jetbrains",
    ticket: "CA-23",
    workflow: "jetbrains.yml",
    jobs: ["core", "plugin", "smoke"],
    run: "gh workflow run jetbrains.yml --ref main",
    what: "plugin core tests, platform tests + verifier, runIde smoke under Xvfb (publish stays off)",
  },
  {
    id: "catalog-dry-run",
    ticket: "CA-02",
    workflow: "catalog.yml",
    jobs: ["publish"],
    run: "gh workflow run catalog.yml --ref main -f dry_run=true",
    what: "build, sign and check catalog.json without uploading",
  },
  {
    id: "release-beta",
    ticket: "CA-01, CA-04, CA-05, MO-02",
    workflow: "release.yml",
    jobs: [
      "release",
      "publish-release",
      "assemble-latest-json",
      "proxy-image",
      "vscode-extension",
    ],
    run: "git tag v<next>-beta.1 && git push origin v<next>-beta.1",
    what: "signed beta release: signature table in the run summary, CLI signing, .vsix, GHCR proxy image",
  },
  {
    id: "release-stable",
    ticket: "CA-05, CA-06",
    workflow: "release.yml",
    jobs: ["assemble-latest-json", "vscode-extension", "package-submit"],
    run: "git tag v<next> && git push origin v<next>",
    what: "first stable release after the secrets: package manifests, Marketplace / Open VSX publish, package-manager PRs",
  },
];

/** Status checks branch protection on `main` should require (job names). */
export const REQUIRED_CHECKS = [
  { context: "Frontend Checks", workflow: "ci.yml", job: "frontend" },
  { context: "Backend Checks", workflow: "ci.yml", job: "backend" },
  { context: "Desktop E2E", workflow: "e2e-desktop.yml", job: "e2e" },
];

/** Problems between the inventory and the parsed workflows (empty = ok). */
export function checkInventory(
  workflows,
  inventory = INVENTORY,
  required = REQUIRED_CHECKS,
) {
  const problems = [];
  const ids = new Set();
  for (const item of inventory) {
    if (ids.has(item.id)) problems.push(`${item.id}: duplicate id`);
    ids.add(item.id);
    const wf = workflows[item.workflow];
    if (!wf) {
      problems.push(`${item.id}: workflow ${item.workflow} not found`);
      continue;
    }
    for (const job of item.jobs) {
      if (!wf.jobs[job])
        problems.push(`${item.id}: job ${item.workflow}#${job} not found`);
    }
    for (const leg of item.legs ?? []) {
      if (!wf.jobs[item.jobs[0]]?.matrixOs.includes(leg)) {
        problems.push(`${item.id}: matrix leg ${leg} not found`);
      }
    }
    if (
      item.run.startsWith("gh workflow run") &&
      !wf.triggers.includes("workflow_dispatch")
    ) {
      problems.push(
        `${item.id}: ${item.workflow} cannot be started by hand (no workflow_dispatch)`,
      );
    }
  }
  for (const r of required) {
    const wf = workflows[r.workflow];
    const job = wf?.jobs[r.job];
    if (!job) {
      problems.push(
        `required check "${r.context}": ${r.workflow}#${r.job} not found`,
      );
      continue;
    }
    if (job.name !== r.context) {
      problems.push(
        `required check "${r.context}": job is named "${job.name}"`,
      );
    }
    if (wf.pullRequestPaths) {
      problems.push(
        `required check "${r.context}": ${r.workflow} filters pull_request by path, so the check would never report on unrelated PRs`,
      );
    }
  }
  return problems;
}

/** Existing required contexts + ours, de-duplicated, order kept. */
export function mergeContexts(existing, required = REQUIRED_CHECKS) {
  const out = [...existing];
  for (const r of required) if (!out.includes(r.context)) out.push(r.context);
  return out;
}

const START = "<!-- ci-first-runs -->";
const END = "<!-- /ci-first-runs -->";

/** Ledger table; `runs` maps inventory id → { url, date }. */
export function ledgerTable(runs = {}, inventory = INVENTORY) {
  const rows = inventory.map((i) => {
    const r = runs[i.id];
    const green = r ? `[${r.date}](${r.url})` : "_pending_";
    return `| \`${i.id}\` | ${i.ticket} | \`${i.workflow}\` ${i.jobs.map((j) => `\`${j}\``).join(", ")} | ${i.what} | \`${i.run}\` | ${green} |`;
  });
  return [
    "| Id | Ticket | Workflow / jobs | What | Start | First green run |",
    "|---|---|---|---|---|---|",
    ...rows,
  ].join("\n");
}

/** Parse the recorded runs back out of the ledger document. */
export function readLedger(text) {
  const runs = {};
  const block = text.split(START)[1]?.split(END)[0] ?? "";
  for (const line of block.split("\n")) {
    const m = /^\| `([\w-]+)` \|.*\| \[(\d{4}-\d{2}-\d{2})\]\((\S+)\) \|$/.exec(
      line,
    );
    if (m) runs[m[1]] = { date: m[2], url: m[3] };
  }
  return runs;
}

/** Rewrite the ledger block of `text` with `runs`. */
export function writeLedger(text, runs, inventory = INVENTORY) {
  const re = new RegExp(`${START}[\\s\\S]*?${END}`);
  if (!re.test(text)) throw new Error("ci-first-runs markers missing");
  return text.replace(re, `${START}\n${ledgerTable(runs, inventory)}\n${END}`);
}

/** Record a green run; validates the id and the URL. */
export function recordRun(text, id, url, date, inventory = INVENTORY) {
  if (!inventory.some((i) => i.id === id))
    throw new Error(`unknown id "${id}"`);
  if (
    !/^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/actions\/runs\/\d+/.test(url)
  ) {
    throw new Error(`not a GitHub Actions run URL: ${url}`);
  }
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) throw new Error(`bad date ${date}`);
  const runs = readLedger(text);
  runs[id] = { url, date };
  return writeLedger(text, runs, inventory);
}
