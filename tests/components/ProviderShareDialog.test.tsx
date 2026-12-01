// FEAT-13: share a provider (secrets only with explicit opt-in + warning)
// and copy it to another app.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

const api = vi.hoisted(() => ({
  buildProviderShareLink: vi.fn(),
  copyProviderToApp: vi.fn(),
}));
vi.mock("@/lib/api/deeplink", () => ({ deeplinkApi: api }));
const copyText = vi.hoisted(() => vi.fn());
vi.mock("@/lib/clipboard", () => ({ copyText }));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

import { ProviderShareDialog } from "@/components/providers/ProviderShareDialog";
import { ProviderActions } from "@/components/providers/ProviderActions";

const provider = {
  id: "p1",
  name: "Relay",
  settingsConfig: {},
} as Provider;

function renderDialog() {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <ProviderShareDialog
        open
        onOpenChange={vi.fn()}
        appId="claude"
        provider={provider}
      />
    </QueryClientProvider>,
  );
}

describe("ProviderShareDialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.buildProviderShareLink.mockImplementation(
      async (_app: string, _id: string, secrets: boolean) =>
        `ccswitch://v1/import?resource=provider&secrets=${secrets}`,
    );
    api.copyProviderToApp.mockResolvedValue("p1-copy");
  });

  it("builds a link without secrets by default", async () => {
    renderDialog();
    const box = screen.getByRole("textbox", {
      name: "provider.share.linkLabel",
    });
    await waitFor(() =>
      expect((box as HTMLTextAreaElement).value).toContain("secrets=false"),
    );
    expect(api.buildProviderShareLink).toHaveBeenCalledWith(
      "claude",
      "p1",
      false,
    );
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: /provider\.share\.copyLink/ }),
    );
    await waitFor(() =>
      expect(copyText).toHaveBeenCalledWith(
        "ccswitch://v1/import?resource=provider&secrets=false",
      ),
    );
  });

  it("includes secrets only after opting in, with a warning", async () => {
    renderDialog();
    fireEvent.click(
      screen.getByRole("checkbox", { name: "provider.share.includeSecrets" }),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "provider.share.secretsWarning",
    );
    await waitFor(() =>
      expect(api.buildProviderShareLink).toHaveBeenLastCalledWith(
        "claude",
        "p1",
        true,
      ),
    );
  });

  it("copies the provider to another app", async () => {
    renderDialog();
    expect(screen.queryByRole("button", { name: "Claude Code" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Codex" }));
    await waitFor(() =>
      expect(api.copyProviderToApp).toHaveBeenCalledWith(
        "claude",
        "p1",
        "codex",
      ),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "provider.share.copiedTo",
        expect.anything(),
      ),
    );
  });
});

describe("ProviderActions share button", () => {
  it("opens sharing when a handler is given", () => {
    const onShare = vi.fn();
    render(
      <ProviderActions
        appId="claude"
        isCurrent={false}
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDuplicate={vi.fn()}
        onDelete={vi.fn()}
        onShare={onShare}
      />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "provider.share.button" }),
    );
    expect(onShare).toHaveBeenCalledTimes(1);
  });
});
