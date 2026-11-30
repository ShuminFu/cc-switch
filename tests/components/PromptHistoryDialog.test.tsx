import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { PromptHistoryDialog } from "@/components/prompts/PromptHistoryDialog";
import type { Prompt, PromptVersion } from "@/lib/api";
import { server } from "../msw/server";

const prompt: Prompt = {
  id: "p1",
  name: "Main",
  content: "line one\nline two (new)",
  enabled: true,
};

const versions: PromptVersion[] = [
  {
    id: 3,
    promptId: "p1",
    name: "Main",
    content: "line one\nline two (new)",
    source: "edit",
    createdAt: 3_000,
  },
  {
    id: 2,
    promptId: "p1",
    name: "Main",
    content: "line one\nline two (old)",
    source: "edit",
    createdAt: 2_000,
  },
];

describe("PL-14 prompt history dialog", () => {
  it("diffs the newest differing version and restores it", async () => {
    const restored: unknown[] = [];
    server.use(
      http.post("http://tauri.local/list_prompt_versions", () =>
        HttpResponse.json(versions),
      ),
      http.post(
        "http://tauri.local/restore_prompt_version",
        async ({ request }) => {
          restored.push(await request.json());
          return HttpResponse.json({ ...prompt, content: versions[1].content });
        },
      ),
    );
    const onRestored = vi.fn();
    const onClose = vi.fn();
    render(
      <PromptHistoryDialog
        appId="claude"
        prompt={prompt}
        onClose={onClose}
        onRestored={onRestored}
      />,
    );

    // The identical newest version is skipped; the diff shows old vs new.
    expect(await screen.findByText("line two (old)")).toBeInTheDocument();
    expect(screen.getByText("line two (new)")).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "prompts.history.restore" }),
    );
    await waitFor(() => expect(onRestored).toHaveBeenCalled());
    expect(restored).toEqual([{ app: "claude", promptId: "p1", versionId: 2 }]);
    expect(onClose).toHaveBeenCalled();
  });

  it("disables restore for a version identical to the current text", async () => {
    server.use(
      http.post("http://tauri.local/list_prompt_versions", () =>
        HttpResponse.json([versions[0]]),
      ),
    );
    render(
      <PromptHistoryDialog
        appId="claude"
        prompt={prompt}
        onClose={() => {}}
        onRestored={() => {}}
      />,
    );
    expect(
      await screen.findByText("prompts.history.sameAsCurrent"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "prompts.history.restore" }),
    ).toBeDisabled();
  });
});
