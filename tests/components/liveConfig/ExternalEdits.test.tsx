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

import { LiveExternalEditsBanner } from "@/components/liveConfig/LiveExternalEditsBanner";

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

describe("LiveExternalEditsBanner (LIVE-F2)", () => {
  it("is hidden without edits", async () => {
    api.checkExternalEdits.mockResolvedValue([]);
    wrap(<LiveExternalEditsBanner appId="claude" />);
    await waitFor(() => expect(api.checkExternalEdits).toHaveBeenCalled());
    expect(screen.queryByText("liveConfig.external.title")).toBeNull();
  });

  it("keeps edits and asks before discarding", async () => {
    api.checkExternalEdits.mockResolvedValue([
      { path: diff.path, state: "modified", diff },
    ]);
    api.keepExternalEdits.mockResolvedValue(undefined);
    api.discardExternalEdits.mockResolvedValue([]);
    wrap(<LiveExternalEditsBanner appId="codex" />);
    expect(
      await screen.findByText("liveConfig.external.title"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText("liveConfig.external.keep"));
    await waitFor(() =>
      expect(api.keepExternalEdits).toHaveBeenCalledWith("codex"),
    );

    fireEvent.click(screen.getByText("liveConfig.external.discard"));
    expect(api.discardExternalEdits).not.toHaveBeenCalled();
    expect(
      await screen.findByText("liveConfig.external.discardTitle"),
    ).toBeInTheDocument();
    const buttons = screen.getAllByText("liveConfig.external.discard");
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() =>
      expect(api.discardExternalEdits).toHaveBeenCalledWith("codex"),
    );
  });
});
