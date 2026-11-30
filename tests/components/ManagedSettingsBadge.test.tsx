import type { ReactNode } from "react";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMock = vi.hoisted(() => ({ overview: vi.fn() }));
vi.mock("@/lib/api/managedSettings", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/managedSettings")>()),
  managedSettingsApi: apiMock,
}));

import { ManagedSettingsBadge } from "@/components/providers/ManagedSettingsBadge";
import { parseManagedOverrideWarning } from "@/lib/api/managedSettings";

function wrap(children: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  );
}

beforeEach(() => {
  apiMock.overview.mockReset();
});

describe("ManagedSettingsBadge (CCS-719)", () => {
  it("shows the badge for a provider whose keys are overridden", async () => {
    apiMock.overview.mockResolvedValue({
      sources: [
        {
          app: "claude",
          path: "/etc/claude-code/managed-settings.json",
          format: "json",
          keys: ["env.ANTHROPIC_BASE_URL"],
        },
      ],
      providerOverrides: { relay: ["env.ANTHROPIC_BASE_URL"] },
    });
    wrap(<ManagedSettingsBadge appId="claude" providerId="relay" />);
    const badge = await screen.findByTestId("managed-settings-badge");
    expect(badge).toHaveTextContent("managedSettings.badge");
    expect(apiMock.overview).toHaveBeenCalledWith("claude");
  });

  it("renders nothing for providers that are not overridden", async () => {
    apiMock.overview.mockResolvedValue({
      sources: [],
      providerOverrides: { other: ["model"] },
    });
    wrap(<ManagedSettingsBadge appId="claude" providerId="relay" />);
    await vi.waitFor(() => expect(apiMock.overview).toHaveBeenCalled());
    expect(screen.queryByTestId("managed-settings-badge")).toBeNull();
  });

  it("does not query apps without managed settings", () => {
    wrap(<ManagedSettingsBadge appId="opencode" providerId="relay" />);
    expect(apiMock.overview).not.toHaveBeenCalled();
  });

  it("parses switch warnings", () => {
    expect(
      parseManagedOverrideWarning(
        "managed_settings_override:/etc/codex/managed_config.toml|model,model_provider",
      ),
    ).toEqual({
      path: "/etc/codex/managed_config.toml",
      keys: ["model", "model_provider"],
    });
    expect(parseManagedOverrideWarning("common_config_merge_failed:x")).toBe(
      null,
    );
  });
});
