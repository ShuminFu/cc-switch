import fs from "node:fs";
import path from "node:path";
import { ESLint, Linter } from "eslint";
import tseslint from "typescript-eslint";
import { describe, expect, it } from "vitest";
import rule, {
  blockHash,
  commentBlocks,
  parsesAsCode,
  stripMarkers,
} from "../../scripts/eslint-rules/no-commented-out-code.js";

/**
 * CCS-1422: commented-out code is an ESLint error, with one exception: the
 * hidden Codex 1M-context UI the maintainer keeps in CodexConfigSections.tsx.
 */
const root = path.resolve(__dirname, "../..");
const eslint = new ESLint({ cwd: root });
const CODEX_FILE = "src/components/providers/forms/CodexConfigSections.tsx";

async function commentedOut(filePath: string, code: string) {
  const [result] = await eslint.lintText(code, {
    filePath: path.join(root, filePath),
  });
  return result.messages.filter(
    (m) => m.ruleId === "local/no-commented-out-code",
  );
}

/** Hashes of the commented-out blocks of a file (what the rule would flag). */
function codeBlockHashes(code: string): string[] {
  const hashes: string[] = [];
  const probe = new Linter({ configType: "flat" });
  probe.verify(
    code,
    [
      {
        files: ["**/*.tsx"],
        languageOptions: {
          parser: tseslint.parser,
          parserOptions: { ecmaFeatures: { jsx: true } },
        },
        plugins: {
          probe: {
            rules: {
              collect: {
                create(context) {
                  return {
                    Program() {
                      for (const block of commentBlocks(context.sourceCode)) {
                        const text = block.comments
                          .map(stripMarkers)
                          .join("\n");
                        if (parsesAsCode(text)) hashes.push(blockHash(text));
                      }
                    },
                  };
                },
              },
            },
          },
        },
        rules: { "probe/collect": "error" },
      },
    ],
    "probe.tsx",
  );
  return hashes;
}

describe("lint: no commented-out code (CCS-1422)", () => {
  it("flags a reintroduced commented JSX block", async () => {
    const messages = await commentedOut(
      "src/components/Example.tsx",
      `export function Example() {
  return (
    <div>
      {/* <label className="x">
        <input type="checkbox" checked={on} onChange={toggle} />
      </label> */}
    </div>
  );
}
`,
    );
    expect(messages).toHaveLength(1);
  });

  it("flags commented-out statements in tests and scripts", async () => {
    const code =
      "const a = 1;\n// const b = compute(a);\n// return b;\nexport { a };\n";
    expect(await commentedOut("tests/lib/Example.test.ts", code)).toHaveLength(
      1,
    );
    expect(await commentedOut("scripts/example.mjs", code)).toHaveLength(1);
  });

  it("flags commented-out JSX in the excepted file too", async () => {
    const original = fs.readFileSync(path.join(root, CODEX_FILE), "utf8");
    const added = original.replace(
      "\n  return (",
      "\n  // const extra = useState(false);\n  // setExtra(true);\n  return (",
    );
    expect(await commentedOut(CODEX_FILE, added)).toHaveLength(1);
  });

  it("accepts prose, shapes, titles and directives", async () => {
    const messages = await commentedOut(
      "src/components/Example.tsx",
      `// Mirror value prop to local state (same pattern as CommonConfigEditor)
// { env: { ANTHROPIC_AUTH_TOKEN, ANTHROPIC_BASE_URL } }
// Note: the proxy restarts after saving.
// See https://example.com/docs for details.
/* eslint-disable-next-line no-console */
export function Example() {
  return (
    <div>
      {/* ID (title) */}
      <span />
    </div>
  );
}
`,
    );
    expect(messages).toEqual([]);
  });

  it("the Codex exception pins exactly the maintainer's existing blocks", async () => {
    const code = fs.readFileSync(path.join(root, CODEX_FILE), "utf8");
    const config = (await eslint.calculateConfigForFile(
      path.join(root, CODEX_FILE),
    )) as {
      rules: Record<
        string,
        [string, { exceptions: { file: string; blocks: string[] }[] }]
      >;
    };
    const [, options] = config.rules["local/no-commented-out-code"];
    expect(options.exceptions).toHaveLength(1);
    const [exception] = options.exceptions;
    expect(exception.file).toBe(CODEX_FILE);
    // When the maintainer removes or restores the blocks, drop the exception.
    expect([...codeBlockHashes(code)].sort()).toEqual(
      [...exception.blocks].sort(),
    );
    expect(await commentedOut(CODEX_FILE, code)).toEqual([]);
  });

  it("the rule is wired with its metadata", () => {
    expect(rule.meta.messages.commentedOut).toContain("CCS-1422");
  });
});
