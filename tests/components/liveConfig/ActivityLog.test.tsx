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

import { ActivityLogPanel } from "@/components/liveConfig/ActivityLogPanel";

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

describe("ActivityLogPanel (UX-F7)", () => {
  it("asks again when a file revert would overwrite later changes", async () => {
    api.listActivity.mockResolvedValue([
      {
        id: "e1",
        timestamp: 1,
        app: "claude",
        action: "providerEdit",
        summary: "My provider",
        files: [
          {
            path: diff.path,
            backup: "/b/1.bak",
            existedBefore: true,
            afterHash: "x",
          },
        ],
        revert: { kind: "restoreFiles" },
      },
    ]);
    api.revertActivity
      .mockResolvedValueOnce({
        status: "conflict",
        conflicts: [diff.path],
        skipped: [],
      })
      .mockResolvedValueOnce({
        status: "reverted",
        conflicts: [],
        skipped: [],
      });
    wrap(<ActivityLogPanel />);

    fireEvent.click(await screen.findByLabelText("liveConfig.activity.revert"));
    const confirm = await screen.findAllByText("liveConfig.activity.revert");
    fireEvent.click(confirm[confirm.length - 1]);
    await waitFor(() =>
      expect(api.revertActivity).toHaveBeenCalledWith("e1", false),
    );

    fireEvent.click(
      await screen.findByText("liveConfig.activity.revertAnyway"),
    );
    await waitFor(() =>
      expect(api.revertActivity).toHaveBeenCalledWith("e1", true),
    );
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "liveConfig.activity.reverted",
      ),
    );
  });
});
