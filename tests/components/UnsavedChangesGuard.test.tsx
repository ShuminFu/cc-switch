// UX-02: Esc on a dirty add/edit form asks before discarding; clean forms
// close at once.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactElement } from "react";
import { describe, expect, it, vi } from "vitest";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { EditProviderDialog } from "@/components/providers/EditProviderDialog";
import McpFormModal from "@/components/mcp/McpFormModal";
import PromptFormPanel from "@/components/prompts/PromptFormPanel";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";
import type { McpServer, Provider } from "@/types";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

function renderWithClient(ui: ReactElement) {
  setSettings({ commonConfigConfirmed: true });
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      {ui}
    </QueryClientProvider>,
  );
}

function escOnPanel() {
  // focus is on a non-text element (the Back button), like a user who
  // tabbed away from the field they edited
  const back = screen.getAllByRole("button", { name: "a11y.back" })[0];
  back.focus();
  fireEvent.keyDown(back, { key: "Escape", code: "Escape" });
}

async function expectAsks(onClose: ReturnType<typeof vi.fn>) {
  expect(
    await screen.findByText("common.discardChangesTitle"),
  ).toBeInTheDocument();
  expect(onClose).not.toHaveBeenCalled();
}

const provider: Provider = {
  id: "p1",
  name: "Relay",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://relay.example",
      ANTHROPIC_AUTH_TOKEN: "sk-x",
    },
  },
  category: "custom",
};

describe("unsaved-changes guard (UX-02)", () => {
  it("add provider: clean form closes at once", async () => {
    const onOpenChange = vi.fn();
    renderWithClient(
      <AddProviderDialog
        open
        appId="claude"
        onOpenChange={onOpenChange}
        onSubmit={vi.fn()}
      />,
    );
    await screen.findByLabelText("provider.name");
    escOnPanel();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(screen.queryByText("common.discardChangesTitle")).toBeNull();
  });

  it("add provider: dirty form asks on Esc and on Cancel", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    renderWithClient(
      <AddProviderDialog
        open
        appId="claude"
        onOpenChange={onOpenChange}
        onSubmit={vi.fn()}
      />,
    );
    await user.type(await screen.findByLabelText("provider.name"), "Mine");
    escOnPanel();
    await expectAsks(onOpenChange);
    await user.click(
      screen.getByRole("button", { name: "common.keepEditing" }),
    );
    expect(screen.getByLabelText("provider.name")).toHaveValue("Mine");

    await user.click(screen.getByRole("button", { name: "common.cancel" }));
    await expectAsks(onOpenChange);
    await user.click(
      screen.getByRole("button", { name: "common.discardChanges" }),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("add provider: typing back the original value is not dirty", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    renderWithClient(
      <AddProviderDialog
        open
        appId="claude"
        onOpenChange={onOpenChange}
        onSubmit={vi.fn()}
      />,
    );
    const name = await screen.findByLabelText("provider.name");
    await user.type(name, "x");
    await user.type(name, "{Backspace}");
    escOnPanel();
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("edit provider: clean closes at once, dirty asks", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    renderWithClient(
      <EditProviderDialog
        open
        appId="claude"
        provider={provider}
        onOpenChange={onOpenChange}
        onSubmit={vi.fn()}
      />,
    );
    const name = await screen.findByLabelText("provider.name");
    await waitFor(() => expect(name).toHaveValue("Relay"));
    escOnPanel();
    expect(onOpenChange).toHaveBeenCalledTimes(1);
    onOpenChange.mockClear();

    await user.type(name, " 2");
    escOnPanel();
    await expectAsks(onOpenChange);
  });

  it("MCP server form: clean closes at once, dirty asks", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderWithClient(<McpFormModal onSave={vi.fn()} onClose={onClose} />);
    await screen.findByRole("dialog");
    escOnPanel();
    expect(onClose).toHaveBeenCalledTimes(1);
    onClose.mockClear();

    await user.type(screen.getAllByRole("textbox")[0], "my-server");
    escOnPanel();
    await expectAsks(onClose);
  });

  it("prompt form: clean closes at once, dirty asks", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderWithClient(
      <PromptFormPanel appId="claude" onSave={vi.fn()} onClose={onClose} />,
    );
    escOnPanel();
    expect(onClose).toHaveBeenCalledTimes(1);
    onClose.mockClear();

    await user.type(screen.getByLabelText("prompts.name"), "Rules");
    escOnPanel();
    await expectAsks(onClose);
  });

  describe("edit modes (loaded data is the baseline)", () => {
    const mcpServer: McpServer = {
      id: "fetch",
      name: "Fetch Server",
      server: { type: "stdio", command: "uvx", args: ["mcp-server-fetch"] },
      apps: { claude: true, codex: false, gemini: false },
      description: "fetches pages",
    } as McpServer;

    it("MCP server form (edit): untouched or focused-only closes, an edit asks", async () => {
      const user = userEvent.setup();
      const onClose = vi.fn();
      renderWithClient(
        <McpFormModal
          editingId="fetch"
          initialData={mcpServer}
          onSave={vi.fn()}
          onClose={onClose}
        />,
      );
      const name = await screen.findByDisplayValue("Fetch Server");
      escOnPanel();
      expect(onClose).toHaveBeenCalledTimes(1);
      onClose.mockClear();

      // focusing a field (first interaction) is not an edit
      await user.click(name);
      escOnPanel();
      expect(onClose).toHaveBeenCalledTimes(1);
      onClose.mockClear();

      await user.type(name, " 2");
      escOnPanel();
      await expectAsks(onClose);
    });

    it("prompt form (edit): clean closes, an edit asks, typing it back is clean", async () => {
      const user = userEvent.setup();
      const onClose = vi.fn();
      renderWithClient(
        <PromptFormPanel
          appId="claude"
          editingId="rules"
          initialData={{
            id: "rules",
            name: "Rules",
            content: "Be terse.",
            description: "house rules",
            enabled: true,
          }}
          onSave={vi.fn()}
          onClose={onClose}
        />,
      );
      const name = screen.getByLabelText("prompts.name");
      await waitFor(() => expect(name).toHaveValue("Rules"));
      escOnPanel();
      expect(onClose).toHaveBeenCalledTimes(1);
      onClose.mockClear();

      await user.type(name, "!");
      escOnPanel();
      await expectAsks(onClose);
      fireEvent.click(
        screen.getByRole("button", { name: "common.keepEditing" }),
      );
      await waitFor(() =>
        expect(screen.queryByText("common.discardChangesTitle")).toBeNull(),
      );

      await user.type(name, "{Backspace}");
      expect(name).toHaveValue("Rules");
      escOnPanel();
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it("universal provider form (edit): clean closes, an edit asks", async () => {
      const user = userEvent.setup();
      const onClose = vi.fn();
      renderWithClient(
        <UniversalProviderFormModal
          isOpen
          onClose={onClose}
          onSave={vi.fn()}
          editingProvider={{
            id: "u1",
            name: "My Gateway",
            providerType: "custom",
            apps: { claude: true, codex: true, gemini: false },
            baseUrl: "https://gw.example.com",
            apiKey: "sk-test",
            models: {},
          }}
        />,
      );
      const name = await screen.findByDisplayValue("My Gateway");
      escOnPanel();
      expect(onClose).toHaveBeenCalledTimes(1);
      onClose.mockClear();

      await user.type(name, " EU");
      escOnPanel();
      await expectAsks(onClose);
    });
  });

  it("universal provider form: clean closes at once, dirty asks", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderWithClient(
      <UniversalProviderFormModal isOpen onClose={onClose} onSave={vi.fn()} />,
    );
    await screen.findByRole("dialog");
    escOnPanel();
    expect(onClose).toHaveBeenCalledTimes(1);
    onClose.mockClear();

    await user.type(screen.getAllByRole("textbox")[0], "Universal");
    escOnPanel();
    await expectAsks(onClose);
  });
});
