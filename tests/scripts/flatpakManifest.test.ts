import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// Shape checks for the Flatpak manifest and its CI workflow (CCS-025).
const read = (rel: string) =>
  fs.readFileSync(path.resolve(__dirname, "../..", rel), "utf8");
const MANIFEST = read("flatpak/com.ccswitch.desktop.yml");
const WORKFLOW = read(".github/workflows/flatpak.yml");

/** The YAML block of one module under `modules:` (to the next `- name:`). */
function moduleBlock(name: string): string {
  const start = MANIFEST.indexOf(`\n  - name: ${name}\n`);
  if (start < 0) throw new Error(`module ${name} not found`);
  const rest = MANIFEST.slice(start + 1);
  const next = rest.slice(1).search(/\n {2}- name: /);
  return next < 0 ? rest : rest.slice(0, next + 1);
}

const runtimeVersion = Number(
  MANIFEST.match(/^runtime-version: '?(\d+)'?$/m)?.[1],
);

describe("flatpak/com.ccswitch.desktop.yml", () => {
  it("builds on a supported GNOME runtime", () => {
    // GNOME 46 and 48 are end-of-life on Flathub.
    expect(runtimeVersion).toBeGreaterThanOrEqual(49);
  });

  it("does not install libdbusmenu bindings into the read-only SDK", () => {
    const dbusmenu = moduleBlock("libdbusmenu-gtk3");
    for (const opt of [
      "--enable-introspection=no",
      "--disable-vala",
      "--disable-tests",
      "--disable-gtk-doc",
    ]) {
      expect(dbusmenu).toContain(`- ${opt}`);
    }
  });

  it("lets the app reach the Secret Service and the tray", () => {
    expect(MANIFEST).toContain("- --talk-name=org.freedesktop.secrets");
    expect(MANIFEST).toContain("- --talk-name=org.kde.StatusNotifierWatcher");
  });

  it("pins git sources to a commit", () => {
    const tags = MANIFEST.match(/^\s+tag: /gm) ?? [];
    const commits = MANIFEST.match(/^\s+commit: [0-9a-f]{40}$/gm) ?? [];
    expect(commits.length).toBe(tags.length);
  });
});

describe(".github/workflows/flatpak.yml", () => {
  it("uses a digest-pinned image that matches the manifest runtime", () => {
    const image = WORKFLOW.match(/^\s+image: (\S+)$/m)?.[1] ?? "";
    expect(image).toMatch(/@sha256:[0-9a-f]{64}$/);
    expect(image).toContain(`:gnome-${runtimeVersion}@`);
  });

  it("smoke-tests the built bundle", () => {
    expect(WORKFLOW).toMatch(
      /\n {2}smoke:\n {4}name: [^\n]+\n {4}needs: flatpak\n/,
    );
    expect(WORKFLOW).toContain("scripts/ci/smoke-flatpak.sh");
    const script = read("scripts/ci/smoke-flatpak.sh");
    expect(script).toContain("org.freedesktop.secrets=talk");
    expect(script).toContain("gnome-keyring-daemon --unlock");
  });
});
