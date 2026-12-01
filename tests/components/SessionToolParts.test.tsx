import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionMessageItem } from "@/components/sessions/SessionMessageItem";
import {
  collectToolResults,
  commandOf,
  maskParts,
} from "@/components/sessions/SessionToolParts";
import {
  filterByTags,
  parseTagQuery,
  pinnedFirst,
  toAnnotationMap,
} from "@/components/sessions/annotations";
import type { SessionMessage } from "@/types";

/** AG-10 fixture: a Claude Code turn with Edit, Write and Bash calls. */
const messages: SessionMessage[] = [
  {
    role: "assistant",
    content: "Editing\n[Tool: Edit]\n[Tool: Write]\n[Tool: Bash]",
    parts: [
      { type: "text", text: "Editing the parser" },
      {
        type: "toolCall",
        id: "e1",
        name: "Edit",
        input: {
          file_path: "src/parser.rs",
          old_string: "fn a() {\n    1\n}",
          new_string: "fn a() {\n    2\n}",
        },
      },
      {
        type: "toolCall",
        id: "w1",
        name: "Write",
        input: { file_path: "notes.md", content: "first\nsecond" },
      },
      {
        type: "toolCall",
        id: "b1",
        name: "Bash",
        input: { command: "OPENAI_API_KEY=sk-proj-abcdefghijkl cargo test" },
      },
    ],
  },
  {
    role: "tool",
    content: "test result: ok. 3 passed",
    parts: [
      {
        type: "toolResult",
        toolUseId: "b1",
        output: "test result: ok. 3 passed",
        isError: false,
      },
    ],
  },
];

function renderMessage(message: SessionMessage) {
  return render(
    <TooltipProvider>
      <SessionMessageItem
        message={message}
        isActive={false}
        toolResults={collectToolResults(messages)}
        onCopy={() => undefined}
      />
    </TooltipProvider>,
  );
}

describe("AG-10: tool calls in the session view", () => {
  it("renders edits as diffs and commands with their output", () => {
    renderMessage({ ...messages[0], parts: maskParts(messages[0].parts!) });
    const calls = screen.getAllByTestId("session-tool-call");
    expect(calls).toHaveLength(3);

    // Edit: unchanged context plus one removed and one added line.
    const edit = within(calls[0]);
    expect(edit.getByText("src/parser.rs")).toBeInTheDocument();
    const editLines = calls[0].querySelectorAll("[data-diff]");
    const removed = Array.from(editLines).filter(
      (l) => l.getAttribute("data-diff") === "del",
    );
    const added = Array.from(editLines).filter(
      (l) => l.getAttribute("data-diff") === "add",
    );
    expect(removed.map((l) => l.textContent)).toEqual(["-    1"]);
    expect(added.map((l) => l.textContent)).toEqual(["+    2"]);

    // Write: every line added.
    const writeLines = calls[1].querySelectorAll("[data-diff='add']");
    expect(Array.from(writeLines).map((l) => l.textContent)).toEqual([
      "+first",
      "+second",
    ]);

    // Bash: the command (masked) and the output of its result.
    expect(calls[2].textContent).toContain("$ OPENAI_API_KEY=•••• cargo test");
    expect(calls[2].textContent).toContain("test result: ok. 3 passed");
    expect(calls[2].textContent).not.toContain("abcdefghijkl");
  });

  it("reads Codex shell commands", () => {
    expect(
      commandOf({
        type: "toolCall",
        name: "shell",
        input: { command: ["bash", "-lc", "ls -la"] },
      }),
    ).toBe("ls -la");
    expect(
      commandOf({ type: "toolCall", name: "Read", input: { file: "x" } }),
    ).toBeUndefined();
  });
});

describe("AG-11: tags and pins", () => {
  const sessions = [
    { providerId: "claude", sessionId: "a" },
    { providerId: "claude", sessionId: "b" },
    { providerId: "codex", sessionId: "c" },
  ];
  const map = toAnnotationMap([
    { providerId: "claude", sessionId: "b", pinned: true, tags: ["bug"] },
    { providerId: "codex", sessionId: "c", pinned: false, tags: ["bugfix"] },
  ]);

  it("splits #tags from the search text", () => {
    expect(parseTagQuery("#Bug parser  #ui")).toEqual({
      tags: ["bug", "ui"],
      text: "parser",
    });
  });

  it("filters by tag prefix and sorts pinned first", () => {
    expect(
      filterByTags(sessions, ["bug"], map).map((s) => s.sessionId),
    ).toEqual(["b", "c"]);
    expect(pinnedFirst(sessions, map).map((s) => s.sessionId)).toEqual([
      "b",
      "a",
      "c",
    ]);
  });
});
