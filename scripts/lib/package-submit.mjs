/**
 * CA-06: turn the manifests from `build-packages.mjs` into version-bump
 * submissions (Homebrew, winget, Scoop, AUR, Flathub). Pure planning here;
 * `scripts/submit-packages.mjs` runs the plan (or prints it with --dry-run).
 *
 * A channel runs only when its token is set, so the release job is a no-op
 * until the owner adds the secrets. The very first submission of each
 * package is manual (packaging/README.md, docs/roadmap/phase3/OWNER-CHECKLIST.md);
 * these steps are the updates that follow.
 */
import fs from "node:fs";
import path from "node:path";

export const SUBMIT_CHANNELS = {
  homebrew: { token: "HOMEBREW_GITHUB_API_TOKEN", runner: "macOS" },
  winget: { token: "WINGET_GITHUB_TOKEN", runner: "Windows" },
  scoop: {
    token: "SCOOP_GITHUB_TOKEN",
    runner: "Linux",
    repoVar: "SCOOP_BUCKET_REPO",
  },
  aur: { token: "AUR_SSH_PRIVATE_KEY", runner: "Linux" },
  flatpak: { token: "FLATHUB_TOKEN", runner: "Linux" },
};

const GIT_ID = [
  "-c",
  "user.name=cc-switch-release-bot",
  "-c",
  "user.email=41898282+github-actions[bot]@users.noreply.github.com",
];

/**
 * Flathub review blockers in the generated manifest/metainfo. Returns a
 * list of problems (empty = ready to submit).
 */
export function flathubReadiness({ manifest, metainfo, minRuntime = null }) {
  const problems = [];
  if (/^\s*-\s*--filesystem=home\s*$/m.test(manifest)) {
    problems.push(
      "finish-args grants --filesystem=home; Flathub wants the managed folders only (see flatpak/README.md, 'precise grants')",
    );
  }
  const rt = /^runtime-version:\s*'?([\d.]+)'?/m.exec(manifest)?.[1];
  if (!rt) problems.push("runtime-version is missing");
  else if (minRuntime && Number(rt) < Number(minRuntime)) {
    problems.push(
      `org.gnome.Platform ${rt} is older than ${minRuntime}, the oldest runtime Flathub still supports`,
    );
  }
  if (!/<screenshots>[\s\S]*<image[\s>]/.test(metainfo)) {
    problems.push("metainfo has no <screenshots> with an <image>");
  }
  if (!/<content_rating\b/.test(metainfo)) {
    problems.push("metainfo has no <content_rating>");
  }
  if (!/<releases>[\s\S]*<release\b/.test(metainfo)) {
    problems.push("metainfo has no <release> entry");
  }
  return problems;
}

/**
 * Plan the submissions. `manifests` is the build-packages output dir,
 * `env` the environment (tokens, SCOOP_BUCKET_REPO, FLATHUB_MIN_RUNTIME),
 * `runner` the OS ("Linux" | "macOS" | "Windows") to run on.
 * Returns `[{ channel, action: "run"|"skip", reason, steps }]` where each
 * step is `{ cmd: string[], cwd?, env?, copy? }`.
 */
export function submissionPlan({
  tag,
  manifests,
  env = {},
  runner = "Linux",
  channels = Object.keys(SUBMIT_CHANNELS),
}) {
  const version = tag.replace(/^v/, "");
  const has = (rel) => fs.existsSync(path.join(manifests, rel));
  const work = (name) => path.join(manifests, "..", `submit-${name}`);
  return channels.map((channel) => {
    const spec = SUBMIT_CHANNELS[channel];
    if (!spec) throw new Error(`unknown channel ${channel}`);
    const skip = (reason) => ({ channel, action: "skip", reason, steps: [] });
    if (!env[spec.token]) return skip(`${spec.token} is not set`);
    if (spec.runner !== runner) return skip(`runs on the ${spec.runner} job`);
    if (/-/.test(version)) return skip("pre-release tags are not submitted");
    switch (channel) {
      case "homebrew":
        if (!has("homebrew/cc-switch.rb"))
          return skip("cask was not generated");
        return {
          channel,
          action: "run",
          reason: `brew bump-cask-pr cc-switch ${version}`,
          steps: [
            {
              cmd: [
                "brew",
                "bump-cask-pr",
                "--no-browse",
                "--no-audit",
                "--version",
                version,
                "cc-switch",
              ],
              env: {
                HOMEBREW_GITHUB_API_TOKEN: "$HOMEBREW_GITHUB_API_TOKEN",
                HOMEBREW_NO_AUTO_UPDATE: "1",
              },
            },
          ],
        };
      case "winget": {
        const dir = `winget/manifests/c/CCSwitch/CCSwitch/${version}`;
        if (!has(dir)) return skip("winget manifests were not generated");
        return {
          channel,
          action: "run",
          reason: `wingetcreate submit CCSwitch.CCSwitch ${version}`,
          steps: [
            {
              cmd: [
                env.WINGETCREATE || "wingetcreate",
                "submit",
                "--token",
                "$WINGET_GITHUB_TOKEN",
                path.join(manifests, dir),
              ],
            },
          ],
        };
      }
      case "scoop": {
        const repo = env[spec.repoVar];
        if (!repo)
          return skip(`${spec.repoVar} (bucket repository) is not set`);
        if (!has("scoop/cc-switch.json"))
          return skip("scoop manifest was not generated");
        const dir = work("scoop");
        const branch = `cc-switch-${version}`;
        return {
          channel,
          action: "run",
          reason: `PR to ${repo}`,
          steps: [
            {
              cmd: ["gh", "repo", "clone", repo, dir, "--", "--depth=1"],
              env: { GH_TOKEN: "$SCOOP_GITHUB_TOKEN" },
            },
            { cmd: ["git", "checkout", "-b", branch], cwd: dir },
            {
              copy: [
                path.join(manifests, "scoop/cc-switch.json"),
                path.join(dir, "bucket/cc-switch.json"),
              ],
            },
            {
              cmd: [
                "git",
                ...GIT_ID,
                "commit",
                "-am",
                `cc-switch: Update to version ${version}`,
              ],
              cwd: dir,
            },
            {
              cmd: ["gh", "auth", "setup-git"],
              env: { GH_TOKEN: "$SCOOP_GITHUB_TOKEN" },
            },
            {
              cmd: ["git", "push", "origin", branch],
              cwd: dir,
              env: { GH_TOKEN: "$SCOOP_GITHUB_TOKEN" },
            },
            {
              cmd: [
                "gh",
                "pr",
                "create",
                "--repo",
                repo,
                "--head",
                branch,
                "--title",
                `cc-switch: Update to version ${version}`,
                "--body",
                "Automated update from the CC Switch release workflow.",
              ],
              cwd: dir,
              env: { GH_TOKEN: "$SCOOP_GITHUB_TOKEN" },
            },
          ],
        };
      }
      case "aur": {
        if (!has("aur/PKGBUILD") || !has("aur/.SRCINFO"))
          return skip("PKGBUILD/.SRCINFO were not generated");
        const dir = work("aur");
        return {
          channel,
          action: "run",
          reason: `push cc-switch-bin ${version} to the AUR`,
          steps: [
            {
              cmd: [
                "git",
                "clone",
                "ssh://aur@aur.archlinux.org/cc-switch-bin.git",
                dir,
              ],
            },
            {
              copy: [
                path.join(manifests, "aur/PKGBUILD"),
                path.join(dir, "PKGBUILD"),
              ],
            },
            {
              copy: [
                path.join(manifests, "aur/.SRCINFO"),
                path.join(dir, ".SRCINFO"),
              ],
            },
            { cmd: ["git", "add", "PKGBUILD", ".SRCINFO"], cwd: dir },
            {
              cmd: ["git", ...GIT_ID, "commit", "-m", `Update to ${version}`],
              cwd: dir,
            },
            { cmd: ["git", "push", "origin", "HEAD:master"], cwd: dir },
          ],
        };
      }
      case "flatpak": {
        const files = [
          "com.ccswitch.desktop.yml",
          "com.ccswitch.desktop.metainfo.xml",
          "com.ccswitch.desktop.desktop",
        ];
        if (!files.every((f) => has(`flatpak/${f}`)))
          return skip("Flathub manifest was not generated");
        const problems = flathubReadiness({
          manifest: fs.readFileSync(
            path.join(manifests, "flatpak", files[0]),
            "utf8",
          ),
          metainfo: fs.readFileSync(
            path.join(manifests, "flatpak", files[1]),
            "utf8",
          ),
          minRuntime: env.FLATHUB_MIN_RUNTIME || null,
        });
        if (problems.length)
          return skip(`not Flathub-ready: ${problems.join("; ")}`);
        const dir = work("flathub");
        const branch = `update-${version}`;
        const repo = "flathub/com.ccswitch.desktop";
        return {
          channel,
          action: "run",
          reason: `PR to ${repo}`,
          steps: [
            {
              cmd: ["gh", "repo", "clone", repo, dir, "--", "--depth=1"],
              env: { GH_TOKEN: "$FLATHUB_TOKEN" },
            },
            { cmd: ["git", "checkout", "-b", branch], cwd: dir },
            ...files.map((f) => ({
              copy: [path.join(manifests, "flatpak", f), path.join(dir, f)],
            })),
            { cmd: ["git", "add", ...files], cwd: dir },
            {
              cmd: ["git", ...GIT_ID, "commit", "-m", `Update to ${version}`],
              cwd: dir,
            },
            {
              cmd: ["gh", "auth", "setup-git"],
              env: { GH_TOKEN: "$FLATHUB_TOKEN" },
            },
            {
              cmd: ["git", "push", "origin", branch],
              cwd: dir,
              env: { GH_TOKEN: "$FLATHUB_TOKEN" },
            },
            {
              cmd: [
                "gh",
                "pr",
                "create",
                "--repo",
                repo,
                "--head",
                branch,
                "--title",
                `Update to ${version}`,
                "--body",
                "Automated update from the CC Switch release workflow.",
              ],
              cwd: dir,
              env: { GH_TOKEN: "$FLATHUB_TOKEN" },
            },
          ],
        };
      }
    }
    return skip("unsupported");
  });
}

/** Shell-like rendering of a plan for --dry-run and the run summary. */
export function formatPlan(plan) {
  const out = [];
  for (const item of plan) {
    out.push(`${item.channel}: ${item.action} — ${item.reason}`);
    for (const s of item.steps) {
      if (s.copy) out.push(`    cp ${s.copy[0]} ${s.copy[1]}`);
      else {
        const envs = Object.entries(s.env ?? {})
          .map(([k, v]) => `${k}=${v} `)
          .join("");
        out.push(
          `    ${s.cwd ? `(cd ${s.cwd} && ` : ""}${envs}${s.cmd.join(" ")}${s.cwd ? ")" : ""}`,
        );
      }
    }
  }
  return out.join("\n") + "\n";
}
