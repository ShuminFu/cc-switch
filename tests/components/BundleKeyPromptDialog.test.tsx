import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

const { api } = vi.hoisted(() => ({
  api: {
    getAll: vi.fn(async () => ({
      p1: {
        id: "p1",
        name: "Acme",
        settingsConfig: { env: { ANTHROPIC_AUTH_TOKEN: "", URL: "https://x" } },
      },
    })),
    update: vi.fn(async () => true),
  },
}));
vi.mock("@/lib/api", () => ({ providersApi: api }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
const t = vi.hoisted(() => (key: string) => key);
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t }) }));

import { BundleKeyPromptDialog } from "@/components/profiles/BundleKeyPromptDialog";

describe("BundleKeyPromptDialog (FEAT-07)", () => {
  it("writes entered keys at their pointers and leaves the rest of the config", async () => {
    const onClose = vi.fn();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <BundleKeyPromptDialog
          open
          onClose={onClose}
          missing={[
            {
              app: "claude",
              providerId: "p1",
              providerName: "Acme",
              fields: ["/env/ANTHROPIC_AUTH_TOKEN"],
            },
          ]}
        />
      </QueryClientProvider>,
    );
    fireEvent.change(screen.getByLabelText("ANTHROPIC_AUTH_TOKEN"), {
      target: { value: " sk-new " },
    });
    fireEvent.click(screen.getByText("common.save"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(api.update).toHaveBeenCalledWith(
      {
        id: "p1",
        name: "Acme",
        settingsConfig: {
          env: { ANTHROPIC_AUTH_TOKEN: "sk-new", URL: "https://x" },
        },
      },
      "claude",
    );
  });

  it("does not save providers whose fields were left empty", async () => {
    api.update.mockClear();
    const onClose = vi.fn();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <BundleKeyPromptDialog
          open
          onClose={onClose}
          missing={[
            {
              app: "claude",
              providerId: "p1",
              providerName: "Acme",
              fields: ["/env/ANTHROPIC_AUTH_TOKEN"],
            },
          ]}
        />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByText("common.save"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(api.update).not.toHaveBeenCalled();
  });
});
