import { describe, expect, it, vi } from "vitest";

vi.mock("@/lib/api/invoke", () => ({
  invoke: vi.fn(async (cmd: string) => {
    if (cmd === "list_session_trash") return [];
    throw new Error(`unexpected ${cmd}`);
  }),
}));

import {
  isTrashableSessionSource,
  SessionNotInTrashError,
  sessionTrashApi,
} from "@/lib/api/sessionTrash";

describe("session trash", () => {
  it("treats SQLite-backed sources as not restorable", () => {
    expect(isTrashableSessionSource("sqlite:/tmp/opencode.db:ses_1")).toBe(
      false,
    );
    expect(isTrashableSessionSource("sqlite:/tmp/state.db#s-1")).toBe(false);
    expect(isTrashableSessionSource("/home/u/.codex/sessions/a.jsonl")).toBe(
      true,
    );
  });

  it("undoDelete throws a typed error when nothing is in the trash", async () => {
    await expect(
      sessionTrashApi.undoDelete("codex", "x"),
    ).rejects.toBeInstanceOf(SessionNotInTrashError);
  });
});
