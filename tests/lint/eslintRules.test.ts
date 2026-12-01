import path from "node:path";
import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

/**
 * The project's custom lint rules, run through the real ESLint config on a
 * virtual file at the given path.
 */
const root = path.resolve(__dirname, "../..");
const eslint = new ESLint({ cwd: root });

async function restrictedSyntax(filePath: string, code: string) {
  const [result] = await eslint.lintText(code, {
    filePath: path.join(root, filePath),
  });
  return result.messages
    .filter((m) => m.ruleId === "no-restricted-syntax")
    .map((m) => m.message);
}

describe("lint: synchronous toast assertions (CCS-1402)", () => {
  it("flags a toast assertion after waiting for another condition", async () => {
    const messages = await restrictedSyntax(
      "tests/components/Example.test.tsx",
      `it("x", async () => {
  await waitFor(() => expect(api.save).toHaveBeenCalled());
  expect(toastSuccessMock).toHaveBeenCalledWith("saved");
  expect(toastMock.error).toHaveBeenCalled();
});
`,
    );
    expect(messages).toHaveLength(2);
    expect(messages[0]).toMatch(/Assert toasts inside waitFor/);
  });

  it("accepts toast assertions inside waitFor and negative checks", async () => {
    const messages = await restrictedSyntax(
      "tests/components/Example.test.tsx",
      `it("x", async () => {
  await waitFor(() => expect(api.save).toHaveBeenCalled());
  await waitFor(() => expect(toastSuccessMock).toHaveBeenCalled());
  expect(toastErrorMock).not.toHaveBeenCalled();
});
`,
    );
    expect(messages).toEqual([]);
  });
});
