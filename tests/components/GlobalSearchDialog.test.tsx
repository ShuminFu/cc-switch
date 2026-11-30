import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { GlobalSearchDialog } from "@/components/ux/GlobalSearchDialog";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }),
}));

class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver ??= RO as unknown as typeof ResizeObserver;
Element.prototype.scrollIntoView ??= () => undefined;

describe("UX-06 global search dialog", () => {
  it("finds providers, MCP servers, skills and prompts, filters by tag and edits tags", async () => {
    const savedTags: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_mcp_servers", () =>
        HttpResponse.json({
          fs: {
            id: "fs",
            name: "Filesystem",
            server: { type: "stdio", command: "npx" },
            apps: {},
            tags: ["local"],
          },
        }),
      ),
      http.post("http://tauri.local/get_installed_skills", () =>
        HttpResponse.json([
          {
            id: "o/r:docs",
            name: "Docs writer",
            directory: "docs",
            apps: {},
            installedAt: 0,
            updatedAt: 0,
          },
        ]),
      ),
      http.post("http://tauri.local/get_prompts", () =>
        HttpResponse.json({
          p1: {
            id: "p1",
            name: "Default reviewer",
            content: "",
            enabled: true,
          },
        }),
      ),
      http.post("http://tauri.local/get_resource_tags", () =>
        HttpResponse.json({ skill: { "o/r:docs": ["local"] } }),
      ),
      http.post("http://tauri.local/set_resource_tags", async ({ request }) => {
        savedTags.push(await request.json());
        return HttpResponse.json({});
      }),
    );
    const onOpenItem = vi.fn();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <GlobalSearchDialog
          open
          onOpenChange={vi.fn()}
          onOpenItem={onOpenItem}
        />
      </QueryClientProvider>,
    );

    const input = screen.getByRole("combobox");
    fireEvent.change(input, { target: { value: "default" } });
    // Providers from several apps and a prompt match "default".
    await screen.findByText("Claude Default");
    expect(screen.getByText("Codex Default")).toBeInTheDocument();
    // The prompt exists for each prompt-capable app.
    expect(screen.getAllByText("Default reviewer")).toHaveLength(3);
    await expectNoSeriousA11yViolations();

    // Tag filter across kinds.
    fireEvent.change(input, { target: { value: "#local" } });
    await screen.findByText("Filesystem");
    expect(screen.getByText("Docs writer")).toBeInTheDocument();
    expect(screen.queryByText("Claude Default")).toBeNull();

    // Groups are ordered provider > MCP > skill > prompt: move the highlight
    // from the MCP server to the skill, then edit its tags.
    fireEvent.keyDown(input, { key: "ArrowDown" });
    const tagInput = await screen.findByRole("textbox", {
      name: "ux.tags.editFor",
    });
    fireEvent.change(tagInput, { target: { value: "local, docs" } });
    fireEvent.submit(tagInput.closest("form")!);
    await waitFor(() =>
      expect(savedTags).toEqual([
        { kind: "skill", id: "o/r:docs", tags: ["local", "docs"] },
      ]),
    );

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(onOpenItem).toHaveBeenCalled());
    expect(onOpenItem.mock.calls[0][0]).toMatchObject({
      kind: "skill",
      id: "o/r:docs",
    });
  });
});
