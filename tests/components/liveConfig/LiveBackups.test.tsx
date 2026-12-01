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

import { LiveBackupsPanel } from "@/components/liveConfig/LiveBackupsPanel";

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

describe("LiveBackupsPanel (LIVE-F3)", () => {
  it("restores a backup only after confirmation", async () => {
    api.listBackups.mockResolvedValue([
      {
        path: diff.path,
        exists: true,
        backups: [{ id: "20261201T000000000-abc.bak", createdAt: 1, size: 10 }],
      },
    ]);
    api.restoreBackup.mockResolvedValue(undefined);
    wrap(<LiveBackupsPanel />);
    fireEvent.click(await screen.findByText("liveConfig.backups.restore"));
    expect(api.restoreBackup).not.toHaveBeenCalled();
    const buttons = await screen.findAllByText("liveConfig.backups.restore");
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() =>
      expect(api.restoreBackup).toHaveBeenCalledWith(
        "claude",
        diff.path,
        "20261201T000000000-abc.bak",
      ),
    );
  });
});
