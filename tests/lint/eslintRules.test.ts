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

describe("lint: query definitions live in src/lib/query (CCS-904)", () => {
  const inline = `import { useQuery } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";
import { providersApi } from "@/lib/api";
export function useThing() {
  return useQuery({
    queryKey: queryKeys.projectBindings,
    queryFn: () => providersApi.listProjectBindings(),
  });
}
`;

  it("fails on an inline queryKey in a component", async () => {
    const messages = await restrictedSyntax(
      "src/components/settings/NewSection.tsx",
      inline,
    );
    expect(messages).toEqual([
      expect.stringMatching(/Define queries in src\/lib\/query/),
    ]);
  });

  it("allows the same definition inside src/lib/query", async () => {
    expect(await restrictedSyntax("src/lib/query/newThing.ts", inline)).toEqual(
      [],
    );
  });

  it("rejects an inline provider-list key even in a legacy file", async () => {
    const messages = await restrictedSyntax(
      "src/components/settings/TeamBundlesSection.tsx",
      `import { useQuery } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";
export function useList(app: string) {
  return useQuery({
    queryKey: queryKeys.providers.list(app),
    queryFn: async () => ({}),
  });
}
`,
    );
    expect(messages).toEqual([expect.stringMatching(/providersListOptions/)]);
  });
});

describe("lint: one error toast per failed action (CCS-1025)", () => {
  async function ruleMessages(filePath: string, code: string, rule: string) {
    const [result] = await eslint.lintText(code, {
      filePath: path.join(root, filePath),
    });
    return result.messages.filter((m) => m.ruleId === rule);
  }

  it("rejects a discarded or handler-returned mutateAsync promise", async () => {
    const messages = await restrictedSyntax(
      "src/components/settings/NewSection.tsx",
      `export function A({ m, run }: { m: { mutateAsync: () => Promise<void> }; run: () => Promise<void> }) {
  void m.mutateAsync();
  return (
    <>
      <button onClick={() => m.mutateAsync()}>a</button>
      <button onClick={m.mutateAsync}>b</button>
      <button onClick={() => void run()}>ok</button>
    </>
  );
}
`,
    );
    expect(messages).toHaveLength(3);
    expect(messages.every((m) => m.includes("CCS-1025"))).toBe(true);
  });

  it("requires useAppMutation outside src/lib/query", async () => {
    const code = `import { useMutation } from "@tanstack/react-query";
export const useX = () => useMutation({ mutationFn: async () => 1 });
`;
    expect(
      await ruleMessages(
        "src/components/settings/NewSection.tsx",
        code,
        "no-restricted-imports",
      ),
    ).toHaveLength(1);
    expect(
      await ruleMessages(
        "src/lib/query/newThing.ts",
        code,
        "no-restricted-imports",
      ),
    ).toHaveLength(0);
  });
});

async function ruleMessagesAt(filePath: string, code: string, rule: string) {
  const [result] = await eslint.lintText(code, {
    filePath: path.join(root, filePath),
  });
  return result.messages.filter((m) => m.ruleId === rule).map((m) => m.message);
}

describe("lint: Tauri events go through the safe helpers (CCS-1030)", () => {
  const code = `import { listen, type UnlistenFn } from "@tauri-apps/api/event";
export const sub = (): Promise<UnlistenFn> => listen("x", () => {});
`;

  it("rejects a raw listen() in components, hooks and src/lib/query", async () => {
    for (const file of [
      "src/components/NewThing.tsx",
      "src/hooks/useNewThing.ts",
      "src/lib/query/newThing.ts",
    ]) {
      expect(
        await ruleMessagesAt(file, code, "no-restricted-imports"),
        file,
      ).toEqual([expect.stringMatching(/useTauriEvent/)]);
    }
  });

  it("allows it in the helpers and the API layer, and type imports anywhere", async () => {
    for (const file of [
      "src/lib/safeListen.ts",
      "src/hooks/useTauriEvent.ts",
      "src/lib/api/newApi.ts",
    ]) {
      expect(
        await ruleMessagesAt(file, code, "no-restricted-imports"),
        file,
      ).toEqual([]);
    }
    expect(
      await ruleMessagesAt(
        "src/hooks/useNewThing.ts",
        `import type { UnlistenFn } from "@tauri-apps/api/event";
export type X = UnlistenFn;
`,
        "no-restricted-imports",
      ),
    ).toEqual([]);
  });
});

describe("lint: targeted query invalidation (CCS-1037)", () => {
  it("rejects invalidating every query, also in hooks and src/lib/query", async () => {
    const code = `import type { QueryClient } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";
export async function f(qc: QueryClient) {
  await qc.invalidateQueries();
  await qc.refetchQueries();
  await qc.invalidateQueries({ queryKey: queryKeys.settings });
}
`;
    for (const file of [
      "src/components/settings/NewSection.tsx",
      "src/hooks/useNewThing.ts",
      "src/lib/query/newThing.ts",
    ]) {
      expect(await restrictedSyntax(file, code), file).toEqual([
        expect.stringMatching(/CCS-1037/),
        expect.stringMatching(/CCS-1037/),
      ]);
    }
  });
});

describe("lint: LazyMotion components only (CCS-1102)", () => {
  it("rejects the full motion component and accepts m", async () => {
    expect(
      await ruleMessagesAt(
        "src/components/NewThing.tsx",
        `import { motion } from "framer-motion";
export const A = () => <motion.div />;
`,
        "no-restricted-imports",
      ),
    ).toEqual([expect.stringMatching(/CCS-1102/)]);
    expect(
      await ruleMessagesAt(
        "src/components/NewThing.tsx",
        `import { AnimatePresence, m } from "framer-motion";
export const A = () => <AnimatePresence><m.div /></AnimatePresence>;
`,
        "no-restricted-imports",
      ),
    ).toEqual([]);
  });
});
