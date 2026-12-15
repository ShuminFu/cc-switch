import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  UPSTREAM_UPDATER_KEY_ID,
  catalogConfig,
  checkReleaseChannel,
  minisignKeyId,
  updaterKeyLine,
} from "../../scripts/ci/check-release-channel.mjs";
import { FORK_RELEASES_URL } from "@/config/constants";

// CCS-013: fork builds update only from the fork's own release channel.
const read = (rel: string) =>
  fs.readFileSync(path.resolve(__dirname, "../..", rel), "utf8");
const TAURI_CONF = JSON.parse(read("src-tauri/tauri.conf.json"));
const CATALOG_RS = read("src-tauri/src/services/catalog.rs");
const RELEASE_CHANNEL_RS = read("src-tauri/src/release_channel.rs");
const RELEASE = read(".github/workflows/release.yml");
const REPO = "ShuminFu/cc-switch";

const UPSTREAM_PUBKEY =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM4MDI4QzlBNTczOTI4RTMKUldUaktEbFhtb3dDeUM5US9kT0FmdGR5Ti9vQzcwa2dTMlpibDVDUmQ2M0VGTzVOWnd0SGpFVlEK";
// Test-only keys (secret keys not kept), also used by the Rust catalog tests.
const TEST_KEY = "RWSGmZsfeFIsiSCs/JSRfD8/Lfp1OFnCiEfSB6W7e0kULAVKwBncgFFT";
const OTHER_KEY = "RWSBmqQn+8wPmpm6ewuBfJ2qgYRwIiUEfQMw4Flc8vh7FpcCxN7tzQqt";
const pubFile = (key: string) =>
  Buffer.from(`untrusted comment: minisign public key\n${key}\n`).toString(
    "base64",
  );
const catalogRs = (keys: string[]) =>
  `pub const CATALOG_PUBLIC_KEYS: &[&str] = &[${keys.map((k) => `"${k}"`).join(", ")}];\n` +
  `pub const CATALOG_URL: &str =\n    "https://github.com/${REPO}/releases/latest/download/preset-catalog-v1.json";`;
const conf = (pubkey: string, endpoints: string[]) => ({
  plugins: { updater: { pubkey, endpoints } },
});
const FORK_ENDPOINT = `https://github.com/${REPO}/releases/latest/download/latest.json`;

describe("check-release-channel", () => {
  it("reads key ids like minisign does", () => {
    expect(minisignKeyId(updaterKeyLine(UPSTREAM_PUBKEY))).toBe(
      UPSTREAM_UPDATER_KEY_ID,
    );
    expect(minisignKeyId(TEST_KEY)).toBe("892C52781F9B9986");
    expect(minisignKeyId("REPLACE_ME")).toBeNull();
  });

  it("accepts a fork key, fork endpoints and a separate catalog key", () => {
    expect(
      checkReleaseChannel({
        tauriConf: conf(pubFile(TEST_KEY), [FORK_ENDPOINT]),
        catalogRs: catalogRs([OTHER_KEY]),
        repository: REPO,
      }),
    ).toEqual([]);
  });

  it("rejects upstream's key, upstream endpoints and a shared catalog key", () => {
    const problems = checkReleaseChannel({
      tauriConf: conf(UPSTREAM_PUBKEY, [
        "https://dl.ccswitch.io/latest.json",
        "https://github.com/farion1231/cc-switch/releases/latest/download/latest.json",
      ]),
      catalogRs: catalogRs([updaterKeyLine(UPSTREAM_PUBKEY)]),
      repository: REPO,
    }).join("\n");
    expect(problems).toContain("upstream's key");
    expect(problems).toContain("dl.ccswitch.io");
    expect(problems).toContain("farion1231");
    expect(problems).toContain("catalog key C8028C9A573928E3 is upstream's");

    expect(
      checkReleaseChannel({
        tauriConf: conf(pubFile(TEST_KEY), [FORK_ENDPOINT]),
        catalogRs: catalogRs([TEST_KEY]),
        repository: REPO,
      }).join("\n"),
    ).toContain("the catalog needs its own key");
  });

  it("the shipped config never trusts upstream and fetches only from the fork", () => {
    const problems = checkReleaseChannel({
      tauriConf: TAURI_CONF,
      catalogRs: CATALOG_RS,
      repository: REPO,
    });
    // Until the maintainer sets the fork key the only allowed problem is the
    // placeholder, which release.yml refuses to publish with.
    for (const problem of problems) {
      expect(problem).toContain("the fork updater key is not set");
    }
    expect(TAURI_CONF.plugins.updater.pubkey).not.toBe(UPSTREAM_PUBKEY);
    expect(catalogConfig(CATALOG_RS).url).toMatch(
      `https://github.com/${REPO}/`,
    );
  });

  it("keeps the frontend releases link in step with the Rust constant", () => {
    expect(RELEASE_CHANNEL_RS).toContain(
      `pub const FORK_RELEASES_URL: &str = "${FORK_RELEASES_URL}";`,
    );
    expect(FORK_RELEASES_URL).toBe(`https://github.com/${REPO}/releases`);
  });
});

describe("release.yml fork channel steps", () => {
  it("refuses to publish unless the release channel is fork-owned", () => {
    expect(RELEASE).toContain(
      "node scripts/ci/check-release-channel.mjs --strict",
    );
  });

  it("signs the preset catalog, verifies it and attaches it to the release", () => {
    expect(RELEASE).toContain("CATALOG_SIGNING_KEY");
    expect(RELEASE).toContain("preset-catalog-v1.json.minisig");
    expect(RELEASE).toMatch(/minisign -V[^\n]*preset-catalog-v1\.json/);
  });
});
