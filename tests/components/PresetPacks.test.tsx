/**
 * Signed preset packs (CCS-735): installed pack presets appear in the
 * provider preset selector; the deep-link review shows a verified pack or
 * the backend's rejection; the settings gallery lists packs (their
 * signing keys live in the shared trust store, CCS-1204).
 */
import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import PackImportPanel from "@/components/packs/PackImportPanel";
import PackGallerySection from "@/components/packs/PackGallerySection";
import { toPackPresetEntries } from "@/config/packPresets";
import type { PackPreset, PackSummary } from "@/lib/api/packs";
import { server } from "../msw/server";

const TAURI = "http://tauri.local";

const packPreset: PackPreset = {
  packId: "acme-relay",
  packName: "Acme Relay Pack",
  app: "claude",
  index: 0,
  preset: {
    name: "Acme Pack Relay",
    websiteUrl: "https://acme.example",
    category: "third_party",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.acme.example",
        ANTHROPIC_AUTH_TOKEN: "",
      },
    },
  },
};

const summary: PackSummary = {
  id: "acme-relay",
  name: "Acme Relay Pack",
  version: "1.0.0",
  vendor: "Acme",
  description: null,
  homepage: "https://acme.example",
  signerName: "Acme",
  signerKeyId: "0123456789ABCDEF",
  sha256: "abc123",
  presets: { claude: ["Acme Pack Relay"] },
  usageScripts: [
    {
      id: "balance",
      name: "Balance",
      file: "scripts/b.js",
      hosts: ["api.acme.example"],
    },
  ],
};

function wrap(children: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <TooltipProvider>{children}</TooltipProvider>
    </QueryClientProvider>,
  );
}

describe("pack presets in the selector (CCS-735)", () => {
  it("maps pack presets per app", () => {
    const entries = toPackPresetEntries(
      [packPreset, { ...packPreset, app: "codex", index: 1 }],
      "claude",
    );
    expect(entries).toHaveLength(1);
    expect(entries[0].id).toBe("pack:acme-relay:claude:0");
    expect(entries[0].preset.name).toBe("Acme Pack Relay");
  });

  it("shows installed pack presets in the provider form and applies them", async () => {
    server.use(
      http.post(`${TAURI}/get_pack_presets`, () =>
        HttpResponse.json([packPreset]),
      ),
    );
    wrap(
      <ProviderForm
        appId="claude"
        submitLabel="save"
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    // A first-use notice dialog may hide the form from role queries.
    const label = await screen.findByText("Acme Pack Relay");
    const button = label.closest("button");
    expect(button).not.toBeNull();
    fireEvent.click(button!);
    await waitFor(() =>
      expect(
        (screen.getByDisplayValue("Acme Pack Relay") as HTMLInputElement).value,
      ).toBe("Acme Pack Relay"),
    );
  });
});

describe("pack deep-link review (CCS-735)", () => {
  it("previews a verified pack and installs the reviewed bytes", async () => {
    const install = vi.fn(() => HttpResponse.json(summary));
    server.use(
      http.post(`${TAURI}/preview_pack_url`, () => HttpResponse.json(summary)),
      http.post(`${TAURI}/install_staged_pack`, install),
    );
    const onClose = vi.fn();
    wrap(
      <Dialog open>
        <DialogContent>
          <PackImportPanel
            url="https://packs.example/acme.ccspack"
            onClose={onClose}
          />
        </DialogContent>
      </Dialog>,
    );
    expect(await screen.findByText(/Acme Relay Pack/)).toBeInTheDocument();
    expect(screen.getByText(/api\.acme\.example/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "packs.install" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(install).toHaveBeenCalledTimes(1);
  });

  it("shows the rejection of an unsigned or tampered pack and cannot install", async () => {
    server.use(
      http.post(
        `${TAURI}/preview_pack_url`,
        () =>
          new HttpResponse(
            "Pack signature does not verify against a trusted vendor key",
            { status: 500 },
          ),
      ),
    );
    wrap(
      <Dialog open>
        <DialogContent>
          <PackImportPanel
            url="https://packs.example/evil.ccspack"
            onClose={vi.fn()}
          />
        </DialogContent>
      </Dialog>,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "trusted vendor key",
    );
    expect(
      screen.getByRole("button", { name: "packs.install" }),
    ).toBeDisabled();
  });
});

describe("pack gallery (CCS-735)", () => {
  it("lists installed packs and points to the shared trust store", async () => {
    server.use(
      http.post(`${TAURI}/list_packs`, () => HttpResponse.json([summary])),
      http.post(`${TAURI}/get_providers`, () => HttpResponse.json({})),
    );
    wrap(<PackGallerySection />);
    expect(await screen.findByTestId("pack-installed")).toHaveTextContent(
      "Acme Relay Pack",
    );
    expect(screen.getByText("packs.trustedKeysMoved")).toBeInTheDocument();
  });
});

describe("pack updates (CCS-1317)", () => {
  it("asks before installing an older version", async () => {
    const install = vi.fn(async ({ request }: { request: Request }) => {
      body = await request.json();
      return HttpResponse.json(summary);
    });
    let body: unknown = null;
    server.use(
      http.post(`${TAURI}/preview_pack_url`, () =>
        HttpResponse.json({
          ...summary,
          installedVersion: "2.0.0",
          downgrade: true,
        }),
      ),
      http.post(`${TAURI}/install_staged_pack`, install),
    );
    wrap(
      <Dialog open>
        <DialogContent>
          <PackImportPanel
            url="https://packs.example/acme.ccspack"
            onClose={vi.fn()}
          />
        </DialogContent>
      </Dialog>,
    );
    expect(await screen.findByTestId("pack-downgrade")).toBeInTheDocument();
    const button = screen.getByRole("button", { name: "packs.install" });
    expect(button).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox"));
    expect(button).not.toBeDisabled();
    fireEvent.click(button);
    await waitFor(() => expect(install).toHaveBeenCalledTimes(1));
    expect(body).toMatchObject({ sha256: "abc123", allowDowngrade: true });
  });

  it("offers to update scripts attached from an older pack version", async () => {
    let body: unknown = null;
    const update = vi.fn(async ({ request }: { request: Request }) => {
      body = await request.json();
      return HttpResponse.json({ updated: 1, skippedModified: 0 });
    });
    server.use(
      http.post(`${TAURI}/list_packs`, () => HttpResponse.json([summary])),
      http.post(`${TAURI}/get_providers`, () => HttpResponse.json({})),
      http.post(`${TAURI}/list_outdated_pack_scripts`, () =>
        HttpResponse.json([
          {
            app: "claude",
            providerId: "p1",
            providerName: "Relay",
            packId: "acme-relay",
            scriptId: "balance",
            attachedVersion: "0.9.0",
            installedVersion: "1.0.0",
            modified: false,
          },
        ]),
      ),
      http.post(`${TAURI}/update_pack_attached_scripts`, update),
    );
    wrap(<PackGallerySection />);
    expect(
      await screen.findByTestId("pack-outdated-scripts"),
    ).toHaveTextContent("packs.scriptsOutdated");
    fireEvent.click(
      screen.getByRole("button", { name: "packs.updateScripts" }),
    );
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
    expect(body).toMatchObject({ packId: "acme-relay" });
  });
});
