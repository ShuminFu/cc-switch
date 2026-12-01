// CCS-918 / CCS-919 / CCS-921 / CCS-1042 / CCS-1417: pnpm check:toolchain
// rules for workflows and the Rust version declarations.
import { spawnSync } from "node:child_process";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  checkNodePnpmVersions,
  checkRustVersions,
  checkWorkflow,
  runBodyLines,
} from "../../scripts/check-toolchain.mjs";

const script = path.resolve(__dirname, "../../scripts/check-toolchain.mjs");

const wf = (...lines) => lines.join("\n");

describe("checkWorkflow", () => {
  it("rejects dtolnay/rust-toolchain and a literal toolchain input", () => {
    const errors = checkWorkflow(
      "x.yml",
      wf(
        "    steps:",
        "      - uses: dtolnay/rust-toolchain@39008827e6b4319a349e9a42dfc90579dd25f1ca # stable",
        "        with:",
        "          toolchain: stable",
      ),
    );
    expect(errors).toEqual([
      expect.stringContaining("x.yml:2: install Rust with"),
      expect.stringContaining("x.yml:4: the Rust toolchain comes from"),
    ]);
  });

  it("rejects npx --yes", () => {
    expect(
      checkWorkflow(
        "x.yml",
        "        run: npx --yes @tauri-apps/cli@2 signer sign f",
      ),
    ).toEqual([expect.stringContaining('"npx --yes"')]);
    expect(checkWorkflow("x.yml", "        run: npx -y foo")).toHaveLength(1);
  });

  it("requires pinned cargo installs", () => {
    const check = (cmd) => checkWorkflow("x.yml", `        run: ${cmd}`);
    expect(check("cargo install tauri-driver --locked")).toEqual([
      expect.stringContaining("needs --version"),
    ]);
    expect(
      check("cargo install --git https://example.invalid/tool"),
    ).toHaveLength(2);
    expect(
      check(
        "cargo install --git https://example.invalid/tool --rev 8c4b34f51b45f5cf08013366d703de464ab871d1 --locked",
      ),
    ).toEqual([]);
    expect(
      check("cargo install tauri-driver --locked --version 2.2.0"),
    ).toEqual([]);
  });

  it("accepts --rev through a variable pinned to a full sha", () => {
    const install =
      '          cargo install --git https://example.invalid/tool --rev "$TOOL_REV" --locked';
    expect(
      checkWorkflow(
        "x.yml",
        wf(
          "env:",
          "  TOOL_REV: 8c4b34f51b45f5cf08013366d703de464ab871d1",
          install,
        ),
      ),
    ).toEqual([]);
    expect(
      checkWorkflow("x.yml", wf("env:", "  TOOL_REV: main", install)),
    ).toEqual([expect.stringContaining("needs --version")]);
  });

  it("rejects brew install", () => {
    expect(
      checkWorkflow(
        "x.yml",
        "          HOMEBREW_NO_AUTO_UPDATE=1 brew install create-dmg",
      ),
    ).toEqual([expect.stringContaining('"brew install"')]);
  });

  it("rejects secrets interpolated into run: bodies only", () => {
    const text = wf(
      "      - name: a",
      "        env:",
      "          KEY: ${{ secrets.KEY }}",
      "        run: |",
      '          echo "$KEY"',
      '          if [ -z "${{ secrets.OTHER }}" ]; then exit 1; fi',
      "      - name: b",
      "        run: echo ${{ secrets.INLINE }}",
      "      - name: c",
      "        with:",
      "          token: ${{ secrets.GITHUB_TOKEN }}",
    );
    expect(checkWorkflow("x.yml", text)).toEqual([
      expect.stringContaining("x.yml:6: pass secrets"),
      expect.stringContaining("x.yml:8: pass secrets"),
    ]);
  });

  it("finds the body of block and inline run: scripts", () => {
    const lines = [
      "      - run: |",
      "          one",
      "",
      "          two",
      "        env:",
      "      - run: inline",
    ];
    expect([...runBodyLines(lines)].sort()).toEqual([1, 3, 5]);
  });

  it("keeps the Node and pnpm rules", () => {
    expect(checkWorkflow("x.yml", "          node-version: 22")).toHaveLength(
      1,
    );
    expect(
      checkWorkflow(
        "x.yml",
        wf(
          "      - uses: pnpm/action-setup@73e46992e05b19abd31f2f3c20e0e7370d762115 # v6.1.1",
          "        with:",
          "          version: 9",
        ),
      ),
    ).toHaveLength(1);
  });
});

describe("checkRustVersions (CCS-1417)", () => {
  const toolchainToml = '[toolchain]\nchannel = "1.95"\n';

  it("accepts an MSRV equal to the pinned toolchain and matching docs", () => {
    expect(
      checkRustVersions({
        toolchainToml,
        cargoToml: 'rust-version = "1.95.0"\n',
        docs: { "README.md": "- Rust 1.95+\n" },
      }),
    ).toEqual([]);
  });

  it("rejects a stale MSRV and stale docs", () => {
    expect(
      checkRustVersions({
        toolchainToml,
        cargoToml: 'rust-version = "1.85.0"\n',
        docs: { "README.md": "- Rust 1.85+\n" },
      }),
    ).toEqual([
      expect.stringContaining("rust-version (1.85.0)"),
      expect.stringContaining('README.md: says "Rust 1.85+"'),
    ]);
  });
});

describe("checkNodePnpmVersions (CCS-1424)", () => {
  const base = { enginesNode: ">=22.12.0", pnpmMajor: "10" };

  it("accepts READMEs that match package.json", () => {
    expect(
      checkNodePnpmVersions({
        ...base,
        docs: { "README.md": "- Node.js 22.12+\n- pnpm 10+\n" },
      }),
    ).toEqual([]);
  });

  it("rejects a stale Node or pnpm version", () => {
    expect(
      checkNodePnpmVersions({
        ...base,
        docs: { "README_JA.md": "- Node.js 18+\n- pnpm 8+\n" },
      }),
    ).toEqual([
      expect.stringContaining('README_JA.md: says "Node.js 18+"'),
      expect.stringContaining('README_JA.md: says "pnpm 8+"'),
    ]);
  });

  it("requires every README to state both", () => {
    expect(
      checkNodePnpmVersions({
        ...base,
        docs: { "README_DE.md": "no versions" },
      }),
    ).toEqual([
      expect.stringContaining(
        "README_DE.md: state the Node.js and pnpm versions",
      ),
    ]);
  });
});

describe("the repository", () => {
  it("passes pnpm check:toolchain", () => {
    const r = spawnSync(process.execPath, [script], { encoding: "utf8" });
    expect(r.stderr).toBe("");
    expect(r.status).toBe(0);
  });
});
