import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { SkillEditorDialog } from "@/components/skills/SkillEditorDialog";
import { server } from "../msw/server";

const wrap = (ui: ReactNode) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

describe("EX-09 skill editor", () => {
  it("validates the front matter and creates the skill for the chosen apps", async () => {
    const created: Array<{ content: string; apps: string[] }> = [];
    server.use(
      http.post("http://tauri.local/validate_skill_md", async ({ request }) => {
        const { content } = (await request.json()) as { content: string };
        const ok = content.includes("name: release-notes");
        return HttpResponse.json({
          name: ok ? "release-notes" : "Bad Name",
          description: "d",
          errors: ok ? [] : ["nameInvalid"],
        });
      }),
      http.post("http://tauri.local/create_skill", async ({ request }) => {
        created.push(
          (await request.json()) as { content: string; apps: string[] },
        );
        return HttpResponse.json({ id: "local:release-notes" });
      }),
    );
    const onClose = vi.fn();
    wrap(
      <SkillEditorDialog skillId={null} currentApp="codex" onClose={onClose} />,
    );
    const editor = screen.getByLabelText("skills.editor.content");
    fireEvent.change(editor, {
      target: { value: "---\nname: Bad Name\ndescription: d\n---\n" },
    });
    expect(await screen.findByTestId("skill-editor-errors")).toHaveTextContent(
      "skills.editor.errors.nameInvalid",
    );
    expect(screen.getByText("common.save")).toBeDisabled();

    const good = "---\nname: release-notes\ndescription: d\n---\n# Notes\n";
    fireEvent.change(editor, { target: { value: good } });
    await waitFor(() =>
      expect(screen.queryByTestId("skill-editor-errors")).toBeNull(),
    );
    await waitFor(() => expect(screen.getByText("common.save")).toBeEnabled());
    fireEvent.click(screen.getByText("common.save"));
    await waitFor(() =>
      expect(created).toEqual([{ content: good, apps: ["codex"] }]),
    );
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });
});
