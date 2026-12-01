import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ProxyAccessTokens } from "@/components/proxy/ProxyAccessTokens";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/components/ui/switch", () => ({
  Switch: ({ checked, onCheckedChange, ...props }: any) => (
    <button
      role="switch"
      aria-checked={checked}
      onClick={() => onCheckedChange?.(!checked)}
      {...props}
    />
  ),
}));

const { api } = vi.hoisted(() => ({
  api: {
    getAccessToken: vi.fn(),
    regenerateAccessToken: vi.fn(),
    getLanClientsEnabled: vi.fn(),
    setLanClientsEnabled: vi.fn(),
    listClientTokens: vi.fn(),
    createClientToken: vi.fn(),
    revokeClientToken: vi.fn(),
    getLanTlsInfo: vi.fn(),
    setLanTlsEnabled: vi.fn(),
  },
}));
vi.mock("@/lib/api/proxy", () => ({ proxyApi: api }));

function renderIt() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ProxyAccessTokens />
    </QueryClientProvider>,
  );
}

describe("ProxyAccessTokens", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.getAccessToken.mockResolvedValue("PROXY_MANAGED-aaa");
    api.getLanClientsEnabled.mockResolvedValue(false);
    api.listClientTokens.mockResolvedValue([]);
    api.getLanTlsInfo.mockResolvedValue({
      enabled: false,
      port: 15722,
      running: false,
    });
  });

  it("shows the access token and regenerates it", async () => {
    api.regenerateAccessToken.mockResolvedValue("PROXY_MANAGED-bbb");
    renderIt();
    const field = (await screen.findByLabelText(
      "proxy.accessToken.label",
    )) as HTMLInputElement;
    await waitFor(() => expect(field.value).toBe("PROXY_MANAGED-aaa"));
    fireEvent.click(
      screen.getByRole("button", { name: "proxy.accessToken.regenerate" }),
    );
    await waitFor(() => expect(field.value).toBe("PROXY_MANAGED-bbb"));
  });

  it("hides device tokens until LAN clients are allowed", async () => {
    api.setLanClientsEnabled.mockResolvedValue(undefined);
    renderIt();
    await screen.findByLabelText("proxy.accessToken.label");
    expect(screen.queryByTestId("proxy-client-tokens")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("switch"));
    await waitFor(() =>
      expect(api.setLanClientsEnabled).toHaveBeenCalledWith(true),
    );
    expect(
      await screen.findByTestId("proxy-client-tokens"),
    ).toBeInTheDocument();
  });

  it("creates and revokes a device token", async () => {
    api.getLanClientsEnabled.mockResolvedValue(true);
    api.createClientToken.mockResolvedValue({
      id: "c1",
      name: "Laptop",
      token: "ccs-client-1",
      createdAt: 1,
    });
    api.revokeClientToken.mockResolvedValue(undefined);
    renderIt();
    const name = await screen.findByLabelText("proxy.accessToken.clientName");
    fireEvent.change(name, { target: { value: "Laptop" } });
    fireEvent.click(
      screen.getByRole("button", { name: /proxy.accessToken.addClient/ }),
    );
    await waitFor(() =>
      expect(api.createClientToken).toHaveBeenCalledWith("Laptop"),
    );
    expect(await screen.findByText("Laptop")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "proxy.accessToken.revoke" }),
    );
    await waitFor(() =>
      expect(api.revokeClientToken).toHaveBeenCalledWith("c1"),
    );
    await waitFor(() =>
      expect(screen.queryByText("Laptop")).not.toBeInTheDocument(),
    );
  });

  it("warns about plain HTTP and shows each device's last use (SEC-09)", async () => {
    api.getLanClientsEnabled.mockResolvedValue(true);
    api.listClientTokens.mockResolvedValue([
      {
        id: "c1",
        name: "Laptop",
        token: "ccs-client-1",
        createdAt: 1,
        lastUsedAt: 1_700_000_000,
        lastPeer: "192.168.1.20",
      },
      { id: "c2", name: "Phone", token: "ccs-client-2", createdAt: 2 },
    ]);
    renderIt();
    expect(
      await screen.findByText("proxy.accessToken.plaintextWarning"),
    ).toBeInTheDocument();
    expect(
      await screen.findByText("proxy.accessToken.lastUsed"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("proxy.accessToken.notUsedYet"),
    ).toBeInTheDocument();
  });

  it("turns on the TLS listener and shows the pins (SEC-09)", async () => {
    api.getLanClientsEnabled.mockResolvedValue(true);
    api.setLanTlsEnabled.mockResolvedValue({
      enabled: true,
      port: 15722,
      running: false,
      certSha256: "AB:CD",
      spkiSha256: "sha256//pin=",
    });
    renderIt();
    const toggle = await screen.findByLabelText("proxy.lanTls.label");
    await waitFor(() => expect(toggle).not.toBeDisabled());
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(api.setLanTlsEnabled).toHaveBeenCalledWith(true),
    );
    expect(await screen.findByText("AB:CD")).toBeInTheDocument();
    expect(screen.getByText("sha256//pin=")).toBeInTheDocument();
    expect(screen.getByText("proxy.lanTls.restartToApply")).toBeInTheDocument();
    // With TLS on, the plain-HTTP warning gives way to the pins.
    await waitFor(() =>
      expect(
        screen.queryByText("proxy.accessToken.plaintextWarning"),
      ).not.toBeInTheDocument(),
    );
  });
});
