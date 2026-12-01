import path from "node:path";
import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

async function restrictedMessages(code: string, filePath: string) {
  const eslint = new ESLint({ cwd: path.resolve(".") });
  const [result] = await eslint.lintText(code, { filePath });
  return result.messages
    .filter((m) => m.ruleId === "no-restricted-syntax")
    .map((m) => ({ line: m.line, message: m.message }));
}

describe("I18N-05: no OS-locale formatting", () => {
  it("flags bare toLocaleString() and hard-coded collation", async () => {
    const code = [
      "export const a = (n: number) => n.toLocaleString();",
      "export const b = (d: Date) => d.toLocaleDateString();",
      "export const c = (d: Date) => d.toLocaleTimeString();",
      'export const d = (x: string, y: string) => x.localeCompare(y, "zh-CN");',
      'export const ok1 = (n: number) => n.toLocaleString("ja-JP");',
      "export const ok2 = (x: string, y: string) => x.localeCompare(y);",
    ].join("\n");
    for (const file of [
      "src/components/usage/format.ts",
      "src/hooks/useAppLocale.ts",
      "src/components/providers/forms/adapters/formSchema.ts",
    ]) {
      const hits = await restrictedMessages(code, file);
      expect(hits.map((h) => h.line)).toEqual([1, 2, 3, 4]);
    }
  }, 60000);
});
