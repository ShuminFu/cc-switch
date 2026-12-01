import { beforeEach, describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import { RemoteAccessPanel } from "@/components/proxy/RemoteAccessPanel";
import { RunningElsewhereNotice } from "@/components/proxy/RemoteAccessNotice";
import { mockCommand } from "../utils/mockCommand";

const wrap = (ui: React.ReactElement) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

const key = (over: Record<string, unknown>) => ({
  id: "k1",
  name: "laptop",
  keyPrefix: "ccsk_abcd",
  scopes: ["proxy"],
  createdAt: 1_800_000_000,
  lastUsedAt: null,
  revokedAt: null,
  expiresAt: null,
  deviceLabel: null,
  pairing: false,
  ...over,
});

describe("MO-05/06 remote access settings", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  it("lists keys, creates one shown once, and revokes after confirming", async () => {
    mockCommand("list_client_keys", [
      key({}),
      key({
        id: "k2",
        name: "Phone",
        scopes: ["read"],
        pairing: true,
        lastUsedAt: 1_800_000_100,
        deviceLabel: "iPhone · Safari",
      }),
    ]);
    mockCommand("get_web_dashboard_enabled", false);
    const creates = mockCommand("create_client_key", ({ name }) => ({
      record: key({ id: "k3", name }),
      key: "ccsk_secretvalue",
    }));
    const revokes = mockCommand("revoke_client_key", null);
    wrap(<RemoteAccessPanel />);

    expect(await screen.findByText("laptop")).toBeInTheDocument();
    expect(screen.getByText("iPhone · Safari")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Key name"), {
      target: { value: "CI runner" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Create key" }));
    await waitFor(() =>
      expect(creates[0]).toEqual({ name: "CI runner", scopes: ["proxy"] }),
    );
    expect(await screen.findByText("ccsk_secretvalue")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Revoke laptop" }));
    const dialogButtons = await screen.findAllByRole("button", {
      name: "Revoke",
    });
    fireEvent.click(dialogButtons[dialogButtons.length - 1]);
    await waitFor(() => expect(revokes[0]).toEqual({ id: "k1" }));
  });

  it("shows a pairing QR code without the key in the visible URL", async () => {
    mockCommand("list_client_keys", []);
    mockCommand("get_web_dashboard_enabled", false);
    mockCommand("create_pairing_qr", {
      url: "http://192.168.1.7:15721/ui/login#key=ccsk_pairing",
      svg: '<svg xmlns="http://www.w3.org/2000/svg"></svg>',
      key: key({ id: "p1", pairing: true, scopes: ["read"] }),
    });
    wrap(<RemoteAccessPanel />);
    fireEvent.click(await screen.findByRole("button", { name: /QR code/ }));
    const img = await screen.findByTestId("pairing-qr");
    expect(img.getAttribute("src")).toMatch(/^data:image\/svg\+xml/);
    expect(
      screen.getByText("http://192.168.1.7:15721/ui/login"),
    ).toBeInTheDocument();
    expect(screen.queryByText(/ccsk_pairing/)).toBeNull();
  });

  it("says when the proxy runs elsewhere", async () => {
    mockCommand("get_proxy_running_elsewhere", {
      pid: 4242,
      kind: "headless",
      address: "0.0.0.0",
      port: 15721,
      startedAt: "",
    });
    wrap(<RunningElsewhereNotice />);
    const notice = await screen.findByTestId("proxy-running-elsewhere");
    expect(notice.textContent).toContain("headless");
    expect(notice.textContent).toContain("4242");
  });
});
