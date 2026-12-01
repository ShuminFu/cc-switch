import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { assetNames, renderPackages } from "../../scripts/lib/packaging.mjs";
import {
  flathubReadiness,
  formatPlan,
  submissionPlan,
} from "../../scripts/lib/package-submit.mjs";

const root = path.resolve(__dirname, "../..");
const TAG = "v3.18.0";
const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0))
    fs.rmSync(d, { recursive: true, force: true });
});

/** Render every channel's manifests into a temp `out/` like CI does. */
function manifests(tag = TAG): string {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-submit-"));
  dirs.push(base);
  const out = path.join(base, "out");
  const checksums = Object.fromEntries(
    Object.values(assetNames(tag)).map((n, i) => [
      n,
      (i + 1).toString(16).padStart(64, "0"),
    ]),
  );
  const { files } = renderPackages({
    tag,
    repo: "acme/cc-switch",
    date: "2026-12-01",
    checksums,
    templatesDir: path.join(root, "packaging/templates"),
    flatpakDir: path.join(root, "flatpak"),
  });
  for (const [rel, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(out, rel)), { recursive: true });
    fs.writeFileSync(path.join(out, rel), text);
  }
  return out;
}

const ALL_TOKENS = {
  HOMEBREW_GITHUB_API_TOKEN: "x",
  WINGET_GITHUB_TOKEN: "x",
  SCOOP_GITHUB_TOKEN: "x",
  SCOOP_BUCKET_REPO: "acme/scoop-bucket",
  AUR_SSH_PRIVATE_KEY: "x",
  FLATHUB_TOKEN: "x",
};

describe("CA-06 package submissions", () => {
  it("does nothing until the owner adds tokens", () => {
    const plan = submissionPlan({ tag: TAG, manifests: manifests() });
    expect(plan.every((p) => p.action === "skip")).toBe(true);
    expect(plan.map((p) => p.reason)).toContain(
      "AUR_SSH_PRIVATE_KEY is not set",
    );
  });

  it("plans the Linux channels with the generated files", () => {
    const out = manifests();
    const plan = submissionPlan({
      tag: TAG,
      manifests: out,
      env: ALL_TOKENS,
      runner: "Linux",
    });
    const by = Object.fromEntries(plan.map((p) => [p.channel, p]));
    expect(by.homebrew.reason).toBe("runs on the macOS job");
    expect(by.winget.reason).toBe("runs on the Windows job");
    expect(by.aur.action).toBe("run");
    expect(by.aur.steps[0].cmd).toEqual([
      "git",
      "clone",
      "ssh://aur@aur.archlinux.org/cc-switch-bin.git",
      path.join(out, "..", "submit-aur"),
    ]);
    expect(by.scoop.action).toBe("run");
    expect(formatPlan(plan)).toContain("gh pr create --repo acme/scoop-bucket");
    // The current manifest still grants the whole home folder.
    expect(by.flatpak.action).toBe("skip");
    expect(by.flatpak.reason).toMatch(/not Flathub-ready: .*--filesystem=home/);
  });

  it("plans Homebrew on macOS and winget on Windows", () => {
    const out = manifests();
    const mac = submissionPlan({
      tag: TAG,
      manifests: out,
      env: ALL_TOKENS,
      runner: "macOS",
      channels: ["homebrew"],
    });
    expect(mac[0].steps[0].cmd).toEqual([
      "brew",
      "bump-cask-pr",
      "--no-browse",
      "--no-audit",
      "--version",
      "3.18.0",
      "cc-switch",
    ]);
    const win = submissionPlan({
      tag: TAG,
      manifests: out,
      env: { ...ALL_TOKENS, WINGETCREATE: "C:\\t\\wingetcreate.exe" },
      runner: "Windows",
      channels: ["winget"],
    });
    expect(win[0].steps[0].cmd?.[0]).toBe("C:\\t\\wingetcreate.exe");
    expect(win[0].steps[0].cmd).toContain("$WINGET_GITHUB_TOKEN");
  });

  it("never submits pre-releases and skips what was not generated", () => {
    const beta = submissionPlan({
      tag: "v3.18.0-beta.1",
      manifests: manifests("v3.18.0-beta.1"),
      env: ALL_TOKENS,
      channels: ["aur"],
    });
    expect(beta[0].reason).toBe("pre-release tags are not submitted");
    const empty = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-empty-"));
    dirs.push(empty);
    const none = submissionPlan({
      tag: TAG,
      manifests: empty,
      env: ALL_TOKENS,
      channels: ["aur", "scoop"],
    });
    expect(none.map((p) => p.reason)).toEqual([
      "PKGBUILD/.SRCINFO were not generated",
      "scoop manifest was not generated",
    ]);
    expect(() =>
      submissionPlan({ tag: TAG, manifests: empty, channels: ["snap"] }),
    ).toThrow(/unknown channel/);
  });
});

describe("CA-06 Flathub readiness", () => {
  it("lists what blocks the current manifest", () => {
    const problems = flathubReadiness({
      manifest: fs.readFileSync(
        path.join(root, "flatpak/com.ccswitch.desktop.yml"),
        "utf8",
      ),
      metainfo: fs.readFileSync(
        path.join(root, "flatpak/com.ccswitch.desktop.metainfo.xml"),
        "utf8",
      ),
      minRuntime: "48",
    });
    expect(problems.join("\n")).toMatch(/--filesystem=home/);
    expect(problems.join("\n")).toMatch(/older than 48/);
  });

  it("passes a manifest that meets the review rules", () => {
    expect(
      flathubReadiness({
        manifest:
          "runtime-version: '49'\nfinish-args:\n  - --filesystem=~/.cc-switch:create\n",
        metainfo:
          "<component><content_rating type='oars-1.1'/><screenshots><screenshot><image>https://x/a.png</image></screenshot></screenshots><releases><release version='1'/></releases></component>",
        minRuntime: "48",
      }),
    ).toEqual([]);
  });
});
