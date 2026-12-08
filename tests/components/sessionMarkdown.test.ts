import { describe, expect, it } from "vitest";
import {
  buildSessionExportFileName,
  buildSessionMarkdown,
  type SessionMarkdownLabels,
} from "@/components/sessions/sessionMarkdown";
import type { SessionMessage, SessionMeta } from "@/types";

const labels: SessionMarkdownLabels = {
  appLabel: "Claude Code",
  projectDir: "Project directory",
  createdAt: "Created",
  lastActive: "Last active",
  roleLabel: (role) => (role === "assistant" ? "AI" : `Role:${role}`),
};

const CREATED = Date.UTC(2026, 0, 2, 3, 4, 5);
const ACTIVE = Date.UTC(2026, 0, 2, 4, 0, 0);

const session = (overrides: Partial<SessionMeta> = {}): SessionMeta => ({
  providerId: "claude",
  sessionId: "abc-123",
  title: "Fix the build",
  summary: "Summary text",
  projectDir: "/work/app",
  createdAt: CREATED,
  lastActiveAt: ACTIVE,
  ...overrides,
});

const headings = (markdown: string) =>
  markdown.split("\n").filter((line) => /^#{1,2} /.test(line));

describe("buildSessionMarkdown", () => {
  it("uses title, then summary, then session id as the top heading", () => {
    expect(buildSessionMarkdown(session(), [], labels)).toMatch(
      /^# Fix the build\n/,
    );
    expect(
      buildSessionMarkdown(session({ title: undefined }), [], labels),
    ).toMatch(/^# Summary text\n/);
    expect(
      buildSessionMarkdown(
        session({ title: "  ", summary: undefined }),
        [],
        labels,
      ),
    ).toMatch(/^# abc-123\n/);
  });

  it("collapses a multi-line title into a single heading line", () => {
    const markdown = buildSessionMarkdown(
      session({ title: "first line\nsecond line" }),
      [],
      labels,
    );
    expect(markdown.split("\n")[0]).toBe("# first line second line");
  });

  it("lists the metadata with ISO timestamps", () => {
    const markdown = buildSessionMarkdown(session(), [], labels);
    expect(markdown).toContain("- Claude Code · `abc-123`");
    expect(markdown).toContain("- Project directory: `/work/app`");
    expect(markdown).toContain("- Created: 2026-01-02T03:04:05.000Z");
    expect(markdown).toContain("- Last active: 2026-01-02T04:00:00.000Z");
  });

  it("omits metadata lines for missing fields", () => {
    const markdown = buildSessionMarkdown(
      session({
        projectDir: null,
        createdAt: undefined,
        lastActiveAt: undefined,
      }),
      [],
      labels,
    );
    expect(markdown).toContain("- Claude Code · `abc-123`");
    expect(markdown).not.toContain("Project directory");
    expect(markdown).not.toContain("Created");
    expect(markdown).not.toContain("Last active");
  });

  it("renders one section per message in order with verbatim content", () => {
    const messages: SessionMessage[] = [
      { role: "user", content: "Hello **there**\n\n- item", ts: CREATED },
      { role: "assistant", content: "Hi! `inline` code" },
      { role: "tool", content: "done", ts: ACTIVE },
    ];
    const markdown = buildSessionMarkdown(session(), messages, labels);

    expect(headings(markdown)).toEqual([
      "# Fix the build",
      "## Role:user · 2026-01-02T03:04:05.000Z",
      "## AI",
      "## Role:tool · 2026-01-02T04:00:00.000Z",
    ]);
    expect(markdown).toContain(
      "## Role:user · 2026-01-02T03:04:05.000Z\n\nHello **there**\n\n- item\n\n## AI",
    );
    expect(markdown).toContain("## AI\n\nHi! `inline` code\n\n");
    expect(markdown.endsWith("done\n")).toBe(true);
  });

  it("wraps content holding an unbalanced fence so later headings stay headings", () => {
    const messages: SessionMessage[] = [
      { role: "assistant", content: "Start:\n```ts\nconst a = 1;" },
      { role: "user", content: "next question" },
    ];
    const markdown = buildSessionMarkdown(session(), messages, labels);

    expect(markdown).toContain(
      "## AI\n\n````\nStart:\n```ts\nconst a = 1;\n````\n\n## Role:user",
    );

    // Walk the document like a CommonMark reader: the next heading must sit
    // outside every fenced block.
    let openFence: string | null = null;
    const outsideHeadings: string[] = [];
    for (const line of markdown.split("\n")) {
      const fence = /^(`{3,})/.exec(line)?.[1];
      if (openFence) {
        if (fence && fence.length >= openFence.length && line === fence) {
          openFence = null;
        }
      } else if (fence) {
        openFence = fence;
      } else if (line.startsWith("## ")) {
        outsideHeadings.push(line);
      }
    }
    expect(openFence).toBeNull();
    expect(outsideHeadings).toEqual(["## AI", "## Role:user"]);
  });

  it.each([
    "<!-- truncated\nlog line",
    "<script setup>\nconst a = 1",
    "<pre>\nraw",
    "<style>\nbody{}",
    "<textarea>\nx",
    "  <SCRIPT>\nalert(1)",
    "output:\n<?php echo 1;",
    "<!DOCTYPE html\nrest",
    "<![CDATA[\nraw",
    "<!-- one -->\n<!-- two",
    "<pre>\r\nraw",
    "progress 10%\r<!-- truncated",
  ])(
    "wraps content with an unterminated HTML block so later headings stay headings: %j",
    (content) => {
      const markdown = buildSessionMarkdown(
        session(),
        [
          { role: "tool", content },
          { role: "user", content: "next question" },
        ],
        labels,
      );
      expect(markdown).toContain(
        `## Role:tool\n\n\`\`\`\n${content}\n\`\`\`\n\n## Role:user`,
      );
    },
  );

  it.each([
    "<div>\nplain",
    "<!-- note -->\ntext",
    "<pre>\nkept\n</pre>\nafter",
    "<script>run()</script>",
    "<!DOCTYPE html>",
    "    <!-- indented code",
    "> <!-- quoted",
    "a <!-- inline",
    "<!-- note -->\r\ntext",
  ])(
    "keeps content with closed or non-blocking HTML verbatim: %j",
    (content) => {
      const markdown = buildSessionMarkdown(
        session(),
        [
          { role: "tool", content },
          { role: "user", content: "next question" },
        ],
        labels,
      );
      expect(markdown).toContain(`## Role:tool\n\n${content}\n\n## Role:user`);
    },
  );

  it("uses a fence longer than the longest backtick run in the content", () => {
    const markdown = buildSessionMarkdown(
      session(),
      [{ role: "assistant", content: "`````\nfive\n`````" }],
      labels,
    );
    expect(markdown).toContain("``````\n`````\nfive\n`````\n``````");
  });
});

describe("buildSessionExportFileName", () => {
  const now = new Date(2026, 0, 2, 12, 0, 0);

  it("builds a dated .md name from the provider and title", () => {
    expect(buildSessionExportFileName(session(), now)).toBe(
      "session-claude-Fix-the-build-20260102.md",
    );
  });

  it("strips path separators, colons and other invalid characters", () => {
    const name = buildSessionExportFileName(
      session({ title: '../a/b\\c: d*e?"f<g>|h' }),
      now,
    );
    expect(name).toBe("session-claude-a-b-c-d-e-f-g-h-20260102.md");
    expect(name).not.toMatch(/[/\\:*?"<>|]/);
  });

  it("keeps CJK letters", () => {
    expect(
      buildSessionExportFileName(session({ title: "修复 构建/问题" }), now),
    ).toBe("session-claude-修复-构建-问题-20260102.md");
  });

  it("falls back to the session id when the title has no usable characters", () => {
    expect(buildSessionExportFileName(session({ title: "///" }), now)).toBe(
      "session-claude-abc-123-20260102.md",
    );
    expect(buildSessionExportFileName(session({ title: undefined }), now)).toBe(
      "session-claude-abc-123-20260102.md",
    );
  });

  it("caps the name at 80 characters and keeps the .md extension", () => {
    const name = buildSessionExportFileName(
      session({ title: "x".repeat(200) }),
      now,
    );
    expect(name.length).toBeLessThanOrEqual(80);
    expect(name.startsWith("session-claude-xxx")).toBe(true);
    expect(name.endsWith("-20260102.md")).toBe(true);

    const cjk = buildSessionExportFileName(
      session({ title: "长".repeat(200) }),
      now,
    );
    expect(cjk.length).toBeLessThanOrEqual(80);
    expect(cjk.endsWith(".md")).toBe(true);
  });
});
