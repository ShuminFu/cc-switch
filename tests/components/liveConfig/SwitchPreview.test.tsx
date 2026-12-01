import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";

const { api, toast } = vi.hoisted(() => ({
  api: {
    previewSwitch: vi.fn(),
    checkExternalEdits: vi.fn(),
    keepExternalEdits: vi.fn(),
    importExternalEdits: vi.fn(),
    discardExternalEdits: vi.fn(),
    listBackups: vi.fn(),
    diffBackup: vi.fn(),
    restoreBackup: vi.fn(),
    listActivity: vi.fn(),
    revertActivity: vi.fn(),
  },
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));
vi.mock("@/lib/api/liveConfig", () => ({ liveConfigApi: api }));
vi.mock("sonner", () => ({ toast }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "files" in opts ? `${key}:${String(opts.files)}` : key,
    i18n: { language: "en" },
  }),
}));

import { DiffView } from "@/components/liveConfig/DiffView";
import { SwitchPreviewDialog } from "@/components/liveConfig/SwitchPreviewDialog";

const diff = {
  path: "/home/u/.claude/settings.json",
  status: "modified",
  diff: '@@ -1,1 +1,1 @@\n-"ANTHROPIC_AUTH_TOKEN": "••••#ab12"\n+"ANTHROPIC_AUTH_TOKEN": "••••#cd34"\n',
  added: 1,
  removed: 1,
  truncated: false,
};

function wrap(node: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{node}</QueryClientProvider>,
  );
}

beforeEach(() => {
  Object.values(api).forEach((fn) => fn.mockReset());
});

describe("DiffView (LIVE-F1)", () => {
  it("renders added and removed lines with counts", () => {
    render(<DiffView diff={diff} />);
    expect(screen.getByText(diff.path)).toBeInTheDocument();
    expect(screen.getByText("+1")).toBeInTheDocument();
    expect(
      screen.getByText('+"ANTHROPIC_AUTH_TOKEN": "••••#cd34"'),
    ).toBeInTheDocument();
  });
});

describe("SwitchPreviewDialog (LIVE-F1)", () => {
  it("shows the dry-run diff and external edits, then confirms", async () => {
    api.previewSwitch.mockResolvedValue({
      mode: "write",
      files: [diff],
      externalEdits: [{ path: diff.path, state: "modified", diff }],
      error: null,
    });
    const onConfirm = vi.fn();
    wrap(
      <SwitchPreviewDialog
        appId="claude"
        provider={{ id: "b", name: "B" }}
        onConfirm={onConfirm}
        onCancel={() => {}}
      />,
    );
    await waitFor(() =>
      expect(api.previewSwitch).toHaveBeenCalledWith("claude", "b"),
    );
    expect(
      await screen.findByText("liveConfig.preview.externalEdits:settings.json"),
    ).toBeInTheDocument();
    expect(screen.getByText(diff.path)).toBeInTheDocument();
    fireEvent.click(screen.getByText("liveConfig.preview.confirm"));
    expect(onConfirm).toHaveBeenCalled();
  });
});
