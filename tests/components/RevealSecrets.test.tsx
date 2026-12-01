import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const previewSwitch = vi.fn();

vi.mock("@/lib/api", () => ({
  providersApi: {
    previewSwitch: (...args: unknown[]) => previewSwitch(...args),
  },
}));

import SwitchPreviewDialog from "@/components/providers/SwitchPreviewDialog";

const preview = (key: string) => ({
  app: "claude",
  providerId: "b",
  mode: "write",
  files: [
    {
      path: "/home/u/.claude/settings.json",
      existed: true,
      deleted: false,
      changed: true,
      diff: `--- a\n+++ b\n@@ -1 +1 @@\n-{}\n+{"ANTHROPIC_AUTH_TOKEN": "${key}"}\n`,
      before: "{}",
      after: `{"ANTHROPIC_AUTH_TOKEN": "${key}"}`,
    },
  ],
  preservedUserKeys: [],
  warnings: [],
});

describe("reveal secrets in the switch preview (CCS-907)", () => {
  useEnLocale([
    "secretReveal.reveal",
    "secretReveal.hide",
    "secretReveal.confirmTitle",
    "secretReveal.confirm",
  ]);

  beforeEach(() => {
    previewSwitch.mockReset();
    previewSwitch.mockImplementation(
      async (_id: string, _app: string, reveal: boolean) =>
        preview(reveal ? "sk-real-secret-value-1234" : "sk-…1234"),
    );
  });

  it("shows masked keys and refetches with reveal only after confirming", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <SwitchPreviewDialog
          app="claude"
          providerId="b"
          providerName="B"
          onConfirm={vi.fn()}
          onCancel={vi.fn()}
        />
      </QueryClientProvider>,
    );
    await screen.findByText(/sk-…1234/);
    expect(previewSwitch).toHaveBeenLastCalledWith("b", "claude", false);
    expect(screen.queryByText(/sk-real-secret/)).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Reveal secrets" }));
    expect(
      await screen.findByText("Show API keys in clear text?"),
    ).toBeInTheDocument();
    expect(previewSwitch).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Reveal" }));
    await waitFor(() =>
      expect(previewSwitch).toHaveBeenLastCalledWith("b", "claude", true),
    );
    await screen.findByText(/sk-real-secret-value-1234/);
    expect(
      screen.getByRole("button", { name: "Hide secrets" }),
    ).toBeInTheDocument();
  });
});
