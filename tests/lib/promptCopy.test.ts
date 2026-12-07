import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Prompt } from "@/lib/api/prompts";

const { getPromptsMock, upsertPromptMock } = vi.hoisted(() => ({
  getPromptsMock: vi.fn(),
  upsertPromptMock: vi.fn(),
}));

vi.mock("@/lib/api/prompts", () => ({
  promptsApi: {
    getPrompts: getPromptsMock,
    upsertPrompt: upsertPromptMock,
  },
}));

import {
  copyPromptToApps,
  getPromptCopyTargets,
  planPromptCopy,
  summarizePromptCopy,
} from "@/lib/promptCopy";

const NOW_MS = 1_700_000_123_456;

const prompt = (overrides: Partial<Prompt> = {}): Prompt => ({
  id: "p-1",
  name: "Team rules",
  content: "# Rules\n\nBe concise.",
  description: "Shared",
  enabled: true,
  createdAt: 1,
  updatedAt: 2,
  ...overrides,
});

describe("planPromptCopy", () => {
  it("creates a disabled copy with the same name, content and description", () => {
    const plan = planPromptCopy(prompt(), {}, NOW_MS);

    expect(plan).toEqual({
      status: "create",
      prompt: {
        id: `prompt-${NOW_MS}`,
        name: "Team rules",
        content: "# Rules\n\nBe concise.",
        description: "Shared",
        enabled: false,
        createdAt: 1_700_000_123,
        updatedAt: 1_700_000_123,
      },
    });
  });

  it("omits the description when the source has none", () => {
    const plan = planPromptCopy(prompt({ description: undefined }), {}, NOW_MS);

    expect(plan.status).toBe("create");
    expect(plan.status === "create" && "description" in plan.prompt).toBe(
      false,
    );
  });

  it("skips a target that already holds the same trimmed content", () => {
    const existing = prompt({
      id: "other",
      name: "Renamed",
      content: "  # Rules\n\nBe concise.\n\n",
      enabled: false,
    });

    expect(planPromptCopy(prompt(), { other: existing }, NOW_MS)).toEqual({
      status: "skipped",
      existingId: "other",
    });
  });

  it("suffixes the id when it is already taken in the target", () => {
    const taken = (id: string) => prompt({ id, content: `other ${id}` });
    const targetPrompts = {
      [`prompt-${NOW_MS}`]: taken(`prompt-${NOW_MS}`),
      [`prompt-${NOW_MS}-2`]: taken(`prompt-${NOW_MS}-2`),
    };

    const plan = planPromptCopy(prompt(), targetPrompts, NOW_MS);

    expect(plan.status === "create" && plan.prompt.id).toBe(
      `prompt-${NOW_MS}-3`,
    );
  });
});

describe("getPromptCopyTargets", () => {
  it("offers every other prompt app but never Claude Desktop", () => {
    expect(getPromptCopyTargets("claude")).toEqual([
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "openclaw",
      "hermes",
    ]);
  });

  it("leaves out hidden apps", () => {
    expect(
      getPromptCopyTargets("codex", {
        claude: true,
        "claude-desktop": true,
        codex: true,
        gemini: false,
        grokbuild: false,
        opencode: true,
        openclaw: false,
        hermes: false,
      }),
    ).toEqual(["claude", "opencode"]);
  });
});

describe("copyPromptToApps", () => {
  beforeEach(() => {
    getPromptsMock.mockReset();
    upsertPromptMock.mockReset();
  });

  it("creates disabled copies, skips duplicates and keeps going after a failure", async () => {
    getPromptsMock.mockImplementation(async (app: string) => {
      if (app === "gemini") throw new Error("db locked");
      if (app === "opencode") {
        return { dup: prompt({ id: "dup", enabled: false }) };
      }
      return {};
    });
    upsertPromptMock.mockResolvedValue(undefined);

    const outcomes = await copyPromptToApps(prompt(), [
      "codex",
      "gemini",
      "opencode",
      "hermes",
    ]);

    expect(outcomes.map(({ app, status }) => [app, status])).toEqual([
      ["codex", "created"],
      ["gemini", "failed"],
      ["opencode", "skipped"],
      ["hermes", "created"],
    ]);
    expect(outcomes[1]).toMatchObject({ error: "db locked" });
    expect(summarizePromptCopy(outcomes)).toEqual({
      created: 2,
      skipped: 1,
      failed: 1,
    });

    expect(upsertPromptMock).toHaveBeenCalledTimes(2);
    expect(upsertPromptMock.mock.calls.map(([app]) => app)).toEqual([
      "codex",
      "hermes",
    ]);
    for (const [, id, sent] of upsertPromptMock.mock.calls) {
      expect(sent.enabled).toBe(false);
      expect(sent.id).toBe(id);
      expect(sent.content).toBe(prompt().content);
    }
  });

  it("records a failed upsert and still copies to the next target", async () => {
    getPromptsMock.mockResolvedValue({});
    upsertPromptMock
      .mockRejectedValueOnce("write refused")
      .mockResolvedValueOnce(undefined);

    const outcomes = await copyPromptToApps(prompt(), ["codex", "gemini"]);

    expect(outcomes).toEqual([
      { app: "codex", status: "failed", error: "write refused" },
      expect.objectContaining({ app: "gemini", status: "created" }),
    ]);
  });
});
