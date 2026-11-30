import { describe, expect, it } from "vitest";
import {
  flattenGroupedRows,
  type SessionProviderGroup,
} from "@/components/sessions/utils";
import type { SessionMeta } from "@/types";

const session = (id: string): SessionMeta =>
  ({
    providerId: "codex",
    sessionId: id,
    sourcePath: `/s/${id}`,
  }) as SessionMeta;

const groups: SessionProviderGroup[] = [
  {
    providerId: "codex",
    sessions: [session("a"), session("b")],
    directories: [
      {
        key: "codex:/x",
        projectDir: "/x",
        label: "x",
        sessions: [session("a")],
      },
      {
        key: "codex:/y",
        projectDir: "/y",
        label: "y",
        sessions: [session("b")],
      },
    ],
  },
  {
    providerId: "claude",
    sessions: [session("c")],
    directories: [
      {
        key: "claude:/z",
        projectDir: "/z",
        label: "z",
        sessions: [session("c")],
      },
    ],
  },
];
const key = (s: SessionMeta) => s.sessionId;
const keys = (p: string[], d: string[]) =>
  flattenGroupedRows(groups, new Set(p), new Set(d), key).map((r) => r.key);

describe("flattenGroupedRows (PERF-02)", () => {
  it("shows only provider headers when everything is collapsed", () => {
    expect(keys([], [])).toEqual(["p:codex", "p:claude"]);
  });

  it("expanding a provider reveals its directory headers but not their sessions", () => {
    expect(keys(["codex"], [])).toEqual([
      "p:codex",
      "d:codex:/x",
      "d:codex:/y",
      "p:claude",
    ]);
  });

  it("matches the nested render order when fully expanded", () => {
    expect(
      keys(["codex", "claude"], ["codex:/x", "codex:/y", "claude:/z"]),
    ).toEqual([
      "p:codex",
      "d:codex:/x",
      "s:a",
      "d:codex:/y",
      "s:b",
      "p:claude",
      "d:claude:/z",
      "s:c",
    ]);
  });

  it("an expanded directory inside a collapsed provider stays hidden", () => {
    expect(keys([], ["codex:/x"])).toEqual(["p:codex", "p:claude"]);
  });
});
