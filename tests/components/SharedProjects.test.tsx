import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { api, toast } = vi.hoisted(() => ({
  api: {
    publishShared: vi.fn(),
    listShared: vi.fn(),
    importShared: vi.fn(),
    unpublishShared: vi.fn(),
    exportBundle: vi.fn(),
    importBundle: vi.fn(),
    shareLink: vi.fn(),
  },
  toast: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("@/lib/api/profiles", () => ({ profilesApi: api }));
vi.mock("@/lib/api", () => ({ settingsApi: {} }));
vi.mock("@/lib/clipboard", () => ({ copyText: vi.fn() }));
vi.mock("sonner", () => ({ toast }));
vi.mock("@/lib/query/profiles", () => ({
  useProfilesQuery: () => ({
    data: {
      profiles: [{ id: "p1", name: "Team", payload: {} }],
      currentIds: {},
    },
  }),
  useUpdateProfileMutation: () => ({ mutate: vi.fn(), isPending: false }),
  useDeleteProfileMutation: () => ({ mutate: vi.fn() }),
}));
// The key prompt has its own tests; here we only check it receives the providers
vi.mock("@/components/profiles/BundleKeyPromptDialog", () => ({
  BundleKeyPromptDialog: ({
    open,
    missing,
  }: {
    open: boolean;
    missing: { providerName: string }[];
  }) =>
    open ? (
      <div data-testid="key-prompt">
        {missing.map((m) => m.providerName).join(",")}
      </div>
    ) : null,
}));
const t = vi.hoisted(
  () => (key: string, opts?: Record<string, unknown>) =>
    opts && "name" in opts ? `${key}:${String(opts.name)}` : key,
);
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t }) }));

import { ProfileManageDialog } from "@/components/profiles/ProfileManageDialog";

const renderDialog = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ProfileManageDialog isOpen onClose={vi.fn()} />
    </QueryClientProvider>,
  );

const importResult = {
  profileId: "new",
  profileName: "Team",
  providersAdded: 1,
  mcpAdded: 0,
  promptsAdded: 0,
  missingSecrets: [
    {
      app: "claude",
      providerId: "gw",
      providerName: "Gateway",
      fields: ["/settingsConfig/env/ANTHROPIC_AUTH_TOKEN"],
    },
  ],
  skillsToInstall: [],
};

describe("Shared projects through sync storage (FEAT-07)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("publishes a project and reports the remote path", async () => {
    api.publishShared.mockResolvedValue({
      fileName: "Team.json",
      backend: "webdav",
      remotePath: "/cc-switch-sync/shared-projects/Team.json",
    });
    renderDialog();
    fireEvent.click(screen.getByLabelText("profiles.shared.publishNamed:Team"));
    await waitFor(() => expect(api.publishShared).toHaveBeenCalledWith("p1"));
    expect(toast.success).toHaveBeenCalledWith("profiles.shared.published");
  });

  it("shows the backend error when publishing fails", async () => {
    api.publishShared.mockRejectedValue(new Error("Cloud sync isn't enabled"));
    renderDialog();
    fireEvent.click(screen.getByLabelText("profiles.shared.publishNamed:Team"));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "profiles.shared.publishFailed",
        {
          description: "Cloud sync isn't enabled",
        },
      ),
    );
  });

  it("lists shared projects, imports one and opens the key prompt", async () => {
    api.listShared.mockResolvedValue([
      {
        fileName: "Team.json",
        name: "Team",
        size: 2048,
        modifiedAt: 1_796_119_200,
      },
    ]);
    api.importShared.mockResolvedValue(importResult);
    renderDialog();

    fireEvent.click(screen.getByText("profiles.shared.import"));
    const importButton = await screen.findByLabelText(
      "profiles.shared.importOneNamed:Team",
    );
    expect(screen.getByText(/2\.0 KB/)).toBeInTheDocument();
    fireEvent.click(importButton);

    await waitFor(() =>
      expect(api.importShared).toHaveBeenCalledWith("Team.json"),
    );
    expect(await screen.findByTestId("key-prompt")).toHaveTextContent(
      "Gateway",
    );
    expect(toast.success).toHaveBeenCalledWith(
      "profiles.bundle.imported:Team",
      expect.anything(),
    );
  });

  it("shows why the list could not be loaded", async () => {
    api.listShared.mockRejectedValue(
      new Error("Cloud sync (WebDAV or S3) isn't enabled."),
    );
    renderDialog();
    fireEvent.click(screen.getByText("profiles.shared.import"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Cloud sync (WebDAV or S3) isn't enabled.",
    );
    expect(api.importShared).not.toHaveBeenCalled();
  });

  it("removes a shared project after confirmation and reloads the list", async () => {
    api.listShared
      .mockResolvedValueOnce([
        { fileName: "Team.json", name: "Team", size: null, modifiedAt: null },
      ])
      .mockResolvedValueOnce([]);
    api.unpublishShared.mockResolvedValue(undefined);
    renderDialog();
    fireEvent.click(screen.getByText("profiles.shared.import"));
    fireEvent.click(
      await screen.findByLabelText("profiles.shared.removeNamed:Team"),
    );
    fireEvent.click(screen.getByText("common.confirm"));

    await waitFor(() =>
      expect(api.unpublishShared).toHaveBeenCalledWith("Team.json"),
    );
    expect(
      await screen.findByText("profiles.shared.empty"),
    ).toBeInTheDocument();
    expect(api.importShared).not.toHaveBeenCalled();
  });
});
