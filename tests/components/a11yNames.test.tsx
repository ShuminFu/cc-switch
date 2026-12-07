import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { UsageDateRangePicker } from "@/components/usage/UsageDateRangePicker";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import ToolsPanel from "@/components/openclaw/ToolsPanel";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import { UniversalProviderCard } from "@/components/universal/UniversalProviderCard";
import { SessionMessageItem } from "@/components/sessions/SessionMessageItem";
import { SessionTocDialog } from "@/components/sessions/SessionToc";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { UniversalProvider } from "@/types";

// Test i18n is initialised with empty resources (tests/setupTests.ts), so
// `t(key)` returns the key itself and `t(key, { defaultValue })` the default.

// Hook results must be referentially stable: ToolsPanel copies `data` into
// state in an effect keyed on it.
const openClawTools = vi.hoisted(() => ({
  profile: "coding" as const,
  allow: ["Bash(*)"],
  deny: ["Write(*)"],
}));

const mcpServers = vi.hoisted(() => ({
  fetch: {
    id: "fetch",
    name: "Fetch",
    server: { type: "stdio", command: "uvx" },
    apps: {
      claude: true,
      codex: false,
      gemini: false,
      opencode: false,
      openclaw: false,
      hermes: false,
    },
  },
}));

vi.mock("@/hooks/useOpenClaw", () => ({
  useOpenClawTools: () => ({ data: openClawTools, isLoading: false }),
  useSaveOpenClawTools: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: mcpServers, isLoading: false }),
  useToggleMcpApp: () => ({ mutateAsync: vi.fn() }),
  useDeleteMcpServer: () => ({ mutateAsync: vi.fn() }),
  useImportMcpFromApps: () => ({ mutateAsync: vi.fn() }),
}));

describe("icon-only controls have accessible names", () => {
  it("names the month navigation buttons of the usage date range picker", () => {
    render(
      <UsageDateRangePicker
        selection={{ preset: "today" }}
        onApply={vi.fn()}
        triggerLabel="Today"
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Today" }));

    expect(
      screen.getByRole("button", { name: "usage.previousMonth" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "usage.nextMonth" }),
    ).toBeInTheDocument();
  });

  it("names the environment warning dismiss button", () => {
    const onDismiss = vi.fn();
    render(
      <EnvWarningBanner
        conflicts={[
          {
            varName: "ANTHROPIC_API_KEY",
            varValue: "sk-test",
            sourceType: "file",
            sourcePath: "/home/user/.zshrc:3",
          },
        ]}
        onDismiss={onDismiss}
        onRefresh={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "common.dismiss" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("names the remove buttons of OpenClaw tool rows", () => {
    render(<ToolsPanel />);

    const removeButtons = screen.getAllByRole("button", {
      name: "common.remove",
    });
    // One allow-list row and one deny-list row.
    expect(removeButtons).toHaveLength(2);
  });

  it("names the session message copy button and reveals it on focus", () => {
    render(
      <TooltipProvider>
        <SessionMessageItem
          message={{ role: "user", content: "hello", ts: 1 }}
          isActive={false}
          onCopy={vi.fn()}
        />
      </TooltipProvider>,
    );

    const copyButton = screen.getByRole("button", { name: "复制内容" });
    expect(copyButton).toHaveClass(
      "opacity-0",
      "group-hover:opacity-100",
      "group-focus-within:opacity-100",
      "focus-visible:opacity-100",
    );
  });

  it("names the floating table-of-contents button", () => {
    render(
      <SessionTocDialog
        items={[
          { index: 0, preview: "one" },
          { index: 2, preview: "two" },
          { index: 4, preview: "three" },
        ]}
        onItemClick={vi.fn()}
        open={false}
        onOpenChange={vi.fn()}
      />,
    );

    expect(
      screen.getByRole("button", { name: "sessionManager.openToc" }),
    ).toBeInTheDocument();
  });
});

describe("hover-only row actions are revealed on keyboard focus", () => {
  it("UnifiedMcpPanel row actions", () => {
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);

    const editButton = screen.getByRole("button", { name: "common.edit" });
    const actions = editButton.parentElement!;
    expect(actions).toHaveClass(
      "opacity-0",
      "group-hover:opacity-100",
      "group-focus-within:opacity-100",
    );
    expect(
      within(actions).getByRole("button", { name: "common.delete" }),
    ).toBeInTheDocument();
    expect(actions.closest(".group")).not.toBeNull();
  });

  it("UniversalProviderCard actions", () => {
    const provider: UniversalProvider = {
      id: "up-1",
      name: "My Gateway",
      providerType: "newapi",
      apps: { claude: true, codex: false, gemini: false },
      baseUrl: "https://example.com",
      apiKey: "sk-test",
      models: {},
    };
    render(
      <UniversalProviderCard
        provider={provider}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onSync={vi.fn()}
        onDuplicate={vi.fn()}
      />,
    );

    const actions = screen.getByRole("button", { name: "编辑" }).parentElement!;
    expect(actions).toHaveClass(
      "opacity-0",
      "group-hover:opacity-100",
      "group-focus-within:opacity-100",
    );
  });
});
