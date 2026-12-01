import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { McpImportConflictsDialog } from "@/components/mcp/McpImportConflictsDialog";

describe("McpImportConflictsDialog (MCP-11)", () => {
  it("replaces the stored spec with the live one on request", async () => {
    const onUseLive = vi.fn().mockResolvedValue(undefined);
    render(
      <McpImportConflictsDialog
        conflicts={[
          {
            id: "diff",
            app: "claude",
            existing: { type: "stdio", command: "old-cmd" },
            live: { type: "stdio", command: "new-cmd" },
          },
        ]}
        servers={{
          diff: {
            id: "diff",
            name: "diff",
            server: { type: "stdio", command: "old-cmd" },
            apps: {
              claude: true,
              codex: false,
              gemini: false,
              grokbuild: false,
              opencode: false,
              hermes: false,
              openclaw: false,
            },
          } as any,
        }}
        onUseLive={onUseLive}
        onClose={() => {}}
      />,
    );
    expect(screen.getByText(/old-cmd/)).toBeInTheDocument();
    expect(screen.getByText(/new-cmd/)).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", {
        name: /importConflicts.useLive|改用应用中的定义|use app definition/i,
      }),
    );
    await waitFor(() => expect(onUseLive).toHaveBeenCalledTimes(1));
    expect(onUseLive.mock.calls[0][0].server.command).toBe("new-cmd");
  });
});
