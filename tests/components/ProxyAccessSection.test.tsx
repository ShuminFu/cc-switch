import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import i18n from "i18next";
import { describe, expect, it } from "vitest";
import { ProxyAccessSection } from "@/components/proxy/ProxyAccessSection";
import { mockInvoke } from "../msw/invokeRecorder";

const wrap = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ProxyAccessSection />
    </QueryClientProvider>,
  );
};

// CCS-048: the proxy panel shows the token (hidden by default), turns strict
// mode on and regenerates the token after a confirmation.
describe("ProxyAccessSection", () => {
  it("toggles strict mode through set_proxy_require_local_token", async () => {
    const { calls } = mockInvoke({ set_proxy_require_local_token: null });
    wrap();
    const toggle = await screen.findByRole("switch");
    await waitFor(() => expect(toggle).not.toBeDisabled());
    expect(toggle).toHaveAttribute("aria-checked", "false");
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(calls).toContainEqual({
        command: "set_proxy_require_local_token",
        args: { enabled: true },
      }),
    );
  });

  it("hides the token until shown and regenerates it after confirming", async () => {
    const { calls } = mockInvoke({
      regenerate_proxy_access_token: "ccsp-new-token",
    });
    wrap();
    const input = await screen.findByDisplayValue("ccsp-test-token");
    expect(input).toHaveAttribute("type", "password");
    fireEvent.click(
      screen.getByRole("button", {
        name: i18n.t("proxy.settings.access.show"),
      }),
    );
    expect(input).toHaveAttribute("type", "text");

    fireEvent.click(
      screen.getByRole("button", {
        name: i18n.t("proxy.settings.access.regenerate"),
      }),
    );
    expect(
      calls.some((c) => c.command === "regenerate_proxy_access_token"),
    ).toBe(false);
    const confirm = await screen.findAllByRole("button", {
      name: i18n.t("proxy.settings.access.regenerate"),
    });
    fireEvent.click(confirm[confirm.length - 1]);
    await waitFor(() =>
      expect(
        calls.some((c) => c.command === "regenerate_proxy_access_token"),
      ).toBe(true),
    );
  });
});
