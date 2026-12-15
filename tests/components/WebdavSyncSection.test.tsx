import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import {
  afterAll,
  beforeAll,
  describe,
  it,
  expect,
  vi,
  beforeEach,
} from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";

import { WebdavSyncSection } from "@/components/settings/WebdavSyncSection";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import {
  SYNC_DB_COMPAT_VERSION,
  SYNC_PROTOCOL_VERSION,
  SYNC_REMOTE_LAYOUT_VERSION,
} from "@/lib/utils/syncProtocol";
import type {
  RemoteSnapshotInfo,
  S3SyncSettings,
  WebDavSyncSettings,
} from "@/types";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

// t returns the key; the params of each call are recorded so a test can render
// them with the real locale templates.
const { translateCalls } = vi.hoisted(() => ({
  translateCalls: [] as Array<[string, Record<string, unknown> | undefined]>,
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) => {
      translateCalls.push([key, params]);
      return key;
    },
  }),
}));

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, ...props }: any) => (
    <button {...props}>{children}</button>
  ),
}));

vi.mock("@/components/ui/input", () => ({
  Input: (props: any) => <input {...props} />,
}));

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

vi.mock("@/components/ui/select", () => ({
  Select: ({ value, onValueChange, children }: any) => (
    <select
      data-testid="webdav-preset-select"
      value={value}
      onChange={(event) => onValueChange?.(event.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: ({ children }: any) => <>{children}</>,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ value, children }: any) => (
    <option value={value}>{children}</option>
  ),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

const { settingsApiMock } = vi.hoisted(() => ({
  settingsApiMock: {
    webdavTestConnection: vi.fn(),
    webdavSyncSaveSettings: vi.fn(),
    webdavSyncFetchRemoteInfo: vi.fn(),
    webdavSyncUpload: vi.fn(),
    webdavSyncDownload: vi.fn(),
    s3TestConnection: vi.fn(),
    s3SyncSaveSettings: vi.fn(),
    s3SyncFetchRemoteInfo: vi.fn(),
    s3SyncUpload: vi.fn(),
    s3SyncDownload: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({
  settingsApi: settingsApiMock,
}));

const baseConfig: WebDavSyncSettings = {
  enabled: true,
  baseUrl: "https://dav.example.com/dav/",
  username: "alice",
  password: "secret",
  remoteRoot: "cc-switch-sync",
  profile: "default",
  autoSync: false,
  status: {},
};

const baseS3Config: S3SyncSettings = {
  enabled: true,
  autoSync: false,
  region: "us-east-1",
  bucket: "my-bucket",
  accessKeyId: "AKIA123",
  secretAccessKey: "",
  remoteRoot: "cc-switch-sync",
  profile: "default",
  status: {},
};

function renderSection(
  config?: WebDavSyncSettings,
  extra: Omit<React.ComponentProps<typeof WebdavSyncSection>, "config"> = {},
) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  const view = render(
    <QueryClientProvider client={client}>
      <WebdavSyncSection config={config} {...extra} />
    </QueryClientProvider>,
  );
  return { ...view, client };
}

describe("WebdavSyncSection", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
    toastInfoMock.mockReset();
    settingsApiMock.webdavTestConnection.mockReset();
    settingsApiMock.webdavSyncSaveSettings.mockReset();
    settingsApiMock.webdavSyncFetchRemoteInfo.mockReset();
    settingsApiMock.webdavSyncUpload.mockReset();
    settingsApiMock.webdavSyncDownload.mockReset();
    settingsApiMock.s3SyncSaveSettings.mockReset();
    settingsApiMock.s3SyncFetchRemoteInfo.mockReset();
    settingsApiMock.s3SyncSaveSettings.mockResolvedValue({ success: true });

    settingsApiMock.webdavSyncSaveSettings.mockResolvedValue({ success: true });
    settingsApiMock.webdavTestConnection.mockResolvedValue({
      success: true,
      message: "ok",
    });
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValue({
      deviceName: "My MacBook",
      createdAt: "2026-02-01T10:00:00Z",
      snapshotId: "snapshot-1",
      version: 2,
      compatible: true,
      artifacts: ["db.sql", "skills.zip"],
    });
    settingsApiMock.webdavSyncUpload.mockResolvedValue({ status: "uploaded" });
    settingsApiMock.webdavSyncDownload.mockResolvedValue({
      status: "downloaded",
    });
  });

  it("shows auto sync error callout when last auto sync failed", () => {
    renderSection({
      ...baseConfig,
      status: {
        lastError: "network timeout",
        lastErrorSource: "auto",
      },
    });

    expect(
      screen.getByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).toBeInTheDocument();
    expect(screen.getByText("network timeout")).toBeInTheDocument();
  });

  it("does not show auto sync error callout for manual sync errors", () => {
    renderSection({
      ...baseConfig,
      status: {
        lastError: "manual upload failed",
        lastErrorSource: "manual",
      },
    });

    expect(
      screen.queryByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).not.toBeInTheDocument();
  });

  it("does not show auto sync error callout when source is missing", () => {
    renderSection({
      ...baseConfig,
      autoSync: true,
      status: {
        lastError: "legacy error without source",
      },
    });

    expect(
      screen.queryByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).not.toBeInTheDocument();
  });

  it("shows validation error when saving without base url", async () => {
    renderSection({ ...baseConfig, baseUrl: "" });

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    expect(toastErrorMock).toHaveBeenCalledWith(
      "settings.webdavSync.missingUrl",
    );
    expect(settingsApiMock.webdavSyncSaveSettings).not.toHaveBeenCalled();
  });

  it("saves settings and auto tests connection", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });
    expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        baseUrl: "https://dav.example.com/dav/",
        username: "alice",
        password: "",
        autoSync: false,
      }),
      false,
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavTestConnection).toHaveBeenCalledWith(
        expect.objectContaining({
          baseUrl: "https://dav.example.com/dav/",
        }),
        true,
      );
    });
    expect(toastSuccessMock).toHaveBeenCalledWith(
      "settings.webdavSync.saveAndTestSuccess",
    );
  });

  it("preserves password only for the single post-save refresh", async () => {
    const view = renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("secret");

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("");
  });

  it("does not preserve password after a later external config refresh", async () => {
    const view = renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("secret");

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection
          config={{ ...baseConfig, username: "bob", password: "" }}
        />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("");
  });

  it("does not submit a preserved password again when testing without touching it", async () => {
    const view = renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.test" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavTestConnection).toHaveBeenLastCalledWith(
        expect.objectContaining({
          password: "",
        }),
        true,
      );
    });
  });

  it("saves auto sync as true after toggle", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("switch", { name: "settings.webdavSync.autoSync" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "confirm.autoSync.confirm" }),
    );
    await waitFor(() => {
      expect(
        screen.getByRole("switch", { name: "settings.webdavSync.autoSync" }),
      ).toHaveAttribute("aria-checked", "true");
    });
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          autoSync: true,
        }),
        false,
      );
    });
  });

  it("warns about plaintext http and saves the explicit opt-in (CCS-134)", async () => {
    renderSection({ ...baseConfig, baseUrl: "http://192.168.1.10:5005/" });

    expect(
      screen.getByText("settings.webdavSync.insecureHttpWarning"),
    ).toBeInTheDocument();
    const toggle = screen.getByRole("switch", {
      name: "settings.webdavSync.allowInsecureHttp",
    });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    fireEvent.click(toggle);
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          baseUrl: "http://192.168.1.10:5005/",
          allowInsecureHttp: true,
        }),
        false,
      );
    });
  });

  it("shows no plaintext warning for https endpoints", () => {
    renderSection(baseConfig);
    expect(
      screen.queryByText("settings.webdavSync.insecureHttpWarning"),
    ).not.toBeInTheDocument();
  });

  it("blocks upload when there are unsaved changes", async () => {
    renderSection(baseConfig);

    fireEvent.change(
      screen.getByPlaceholderText("settings.webdavSync.usernamePlaceholder"),
      { target: { value: "bob" } },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );

    expect(toastErrorMock).toHaveBeenCalledWith(
      "settings.webdavSync.unsavedChanges",
    );
    expect(settingsApiMock.webdavSyncFetchRemoteInfo).not.toHaveBeenCalled();
  });

  it("disables sync buttons until config is saved", () => {
    renderSection(undefined);

    const uploadButton = screen.getByRole("button", {
      name: "settings.webdavSync.upload",
    });
    const downloadButton = screen.getByRole("button", {
      name: "settings.webdavSync.download",
    });

    expect(uploadButton).toBeDisabled();
    expect(downloadButton).toBeDisabled();
    expect(settingsApiMock.webdavSyncFetchRemoteInfo).not.toHaveBeenCalled();
  });

  it("fetches remote info and uploads after confirmation", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmUpload.confirm",
      }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });
    expect(toastSuccessMock).toHaveBeenCalledWith(
      "settings.webdavSync.uploadSuccess",
    );
  });

  it("blocks upload confirmation if form changes after dialog opens", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.change(screen.getByPlaceholderText("cc-switch-sync"), {
      target: { value: "new-root" },
    });
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmUpload.confirm",
      }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.unsavedChanges",
      );
    });
    expect(settingsApiMock.webdavSyncUpload).not.toHaveBeenCalled();
  });

  it("fetches remote info and downloads after confirmation", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncDownload).toHaveBeenCalledTimes(1);
    });
    expect(toastSuccessMock).toHaveBeenCalledWith(
      "settings.webdavSync.downloadSuccess",
    );
  });

  it("blocks download confirmation if form changes after dialog opens", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.change(screen.getByPlaceholderText("default"), {
      target: { value: "new-profile" },
    });
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.unsavedChanges",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
  });

  it("shows info when no remote snapshot is found for download", async () => {
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValueOnce({
      empty: true,
    });
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(toastInfoMock).toHaveBeenCalledWith(
        "settings.webdavSync.noRemoteData",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
  });

  it("blocks download when remote snapshot is incompatible", async () => {
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValueOnce({
      deviceName: "Legacy Machine",
      createdAt: "2025-01-01T00:00:00Z",
      snapshotId: "legacy-snapshot",
      version: 1,
      compatible: false,
      artifacts: ["db.sql"],
    });
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.incompatibleVersion",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    ).not.toBeInTheDocument();
  });

  it("shows error when download fails after confirmation", async () => {
    settingsApiMock.webdavSyncDownload.mockRejectedValueOnce(new Error("boom"));
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.downloadFailed",
      );
    });
  });

  it("shows a conflict banner instead of the error callout and offers download/overwrite", async () => {
    renderSection({
      ...baseConfig,
      autoSync: true,
      status: {
        lastError: "remote changed",
        lastErrorSource: "auto",
        remoteConflict: true,
      },
    });

    expect(screen.getByText("settings.syncConflict.title")).toBeInTheDocument();
    expect(
      screen.queryByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: /settings.syncConflict.overwrite/ }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });
    expect(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmUpload.confirm",
      }),
    ).toBeInTheDocument();
  });

  it("allows manual upload when the remote manifest is unreadable", async () => {
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValue({
      unreadable: true,
      error: "invalid JSON",
    });
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );

    await waitFor(() => {
      expect(
        screen.getByText("settings.syncConflict.unreadableRemote"),
      ).toBeInTheDocument();
    });
    expect(toastErrorMock).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmUpload.confirm",
      }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });
  });

  it("refuses to download an unreadable remote manifest", async () => {
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValue({
      unreadable: true,
      error: "invalid JSON",
    });
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.downloadFailed",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
  });

  describe("enabled-state handling (CCS-083)", () => {
    it("disables WebDAV upload/download and offers one-click enable when saved but disabled", async () => {
      renderSection({ ...baseConfig, enabled: false });

      expect(
        screen.getByRole("button", { name: "settings.webdavSync.upload" }),
      ).toBeDisabled();
      expect(
        screen.getByRole("button", { name: "settings.webdavSync.download" }),
      ).toBeDisabled();
      expect(
        screen.getByText("settings.webdavSync.syncDisabled"),
      ).toBeInTheDocument();

      fireEvent.click(
        screen.getByRole("button", { name: "settings.webdavSync.enableSync" }),
      );

      await waitFor(() => {
        expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
          expect.objectContaining({
            enabled: true,
            baseUrl: baseConfig.baseUrl,
          }),
          false,
        );
      });
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).not.toHaveBeenCalled();
    });

    it("disables S3 upload/download and shows the disabled hint when saved without Enabled", () => {
      renderSection(undefined, {
        s3Config: { ...baseS3Config, enabled: false },
      });

      fireEvent.change(screen.getAllByTestId("webdav-preset-select")[0], {
        target: { value: "s3" },
      });

      expect(
        screen.getByRole("button", { name: "settings.s3Sync.upload" }),
      ).toBeDisabled();
      expect(
        screen.getByRole("button", { name: "settings.s3Sync.download" }),
      ).toBeDisabled();
      expect(
        screen.getByText("settings.s3Sync.syncDisabled"),
      ).toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "settings.s3Sync.enableSync" }),
      ).toBeInTheDocument();
    });

    it("re-enables a saved WebDAV config when switching back from S3", async () => {
      renderSection(
        { ...baseConfig, enabled: false, autoSync: false },
        { s3Config: baseS3Config },
      );

      fireEvent.change(screen.getAllByTestId("webdav-preset-select")[0], {
        target: { value: "webdav" },
      });
      fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));

      await waitFor(() => {
        expect(settingsApiMock.s3SyncSaveSettings).toHaveBeenCalledWith(
          expect.objectContaining({ enabled: false, autoSync: false }),
          false,
        );
        expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
          expect.objectContaining({ enabled: true, autoSync: false }),
          false,
        );
      });
    });

    it("includes the backend error text when fetching remote info for upload fails", async () => {
      settingsApiMock.webdavSyncFetchRemoteInfo.mockRejectedValueOnce(
        new Error("WebDAV sync is disabled."),
      );
      renderSection(baseConfig);

      fireEvent.click(
        screen.getByRole("button", { name: "settings.webdavSync.upload" }),
      );

      await waitFor(() => {
        expect(toastErrorMock).toHaveBeenCalledWith(
          "settings.webdavSync.fetchRemoteFailed",
          { description: "WebDAV sync is disabled." },
        );
      });
    });

    it("includes the backend error text when fetching S3 remote info fails", async () => {
      settingsApiMock.s3SyncFetchRemoteInfo.mockRejectedValueOnce(
        new Error("S3 request failed: 403"),
      );
      renderSection(undefined, { s3Config: baseS3Config });

      fireEvent.click(
        screen.getByRole("button", { name: "settings.s3Sync.upload" }),
      );

      await waitFor(() => {
        expect(toastErrorMock).toHaveBeenCalledWith(
          "settings.s3Sync.fetchRemoteFailed",
          { description: "S3 request failed: 403" },
        );
      });
    });

    it("asks for auto-sync confirmation the first time S3 auto-sync is turned on", async () => {
      const onAutoSave = vi.fn().mockResolvedValue(undefined);
      renderSection(undefined, {
        s3Config: baseS3Config,
        settings: { autoSyncConfirmed: false } as any,
        onAutoSave,
      });

      const s3AutoSync = () =>
        screen.getByRole("switch", { name: "settings.s3Sync.autoSync" });
      fireEvent.click(s3AutoSync());
      expect(s3AutoSync()).toHaveAttribute("aria-checked", "false");

      fireEvent.click(
        screen.getByRole("button", { name: "confirm.autoSync.confirm" }),
      );

      await waitFor(() => {
        expect(onAutoSave).toHaveBeenCalledWith({ autoSyncConfirmed: true });
        expect(s3AutoSync()).toHaveAttribute("aria-checked", "true");
      });
    });
  });
});

describe("WebdavSyncSection download live cleanup (CCS-205)", () => {
  const BACKUP = "/home/u/.cc-switch/backups/claude/claude_1.json";
  const REMOTE: RemoteSnapshotInfo = {
    deviceName: "Other Machine",
    createdAt: "2026-12-01T00:00:00Z",
    snapshotId: "snapshot-2",
    version: SYNC_PROTOCOL_VERSION,
    protocolVersion: SYNC_PROTOCOL_VERSION,
    dbCompatVersion: SYNC_DB_COMPAT_VERSION,
    compatible: true,
    artifacts: ["db.sql"],
    layout: "current",
    remotePath: `/cc-switch-sync/v${SYNC_REMOTE_LAYOUT_VERSION}/db-v${SYNC_DB_COMPAT_VERSION}/default`,
  };
  const SECTIONS = [
    {
      section: "webdavSync",
      open: () => renderSection(baseConfig),
      fetchRemoteInfo: settingsApiMock.webdavSyncFetchRemoteInfo,
      download: settingsApiMock.webdavSyncDownload,
    },
    {
      section: "s3Sync",
      open: () => renderSection(undefined, { s3Config: baseS3Config }),
      fetchRemoteInfo: settingsApiMock.s3SyncFetchRemoteInfo,
      download: settingsApiMock.s3SyncDownload,
    },
  ];

  beforeEach(() => {
    translateCalls.length = 0;
    toastSuccessMock.mockReset();
    toastWarningMock.mockReset();
    toastInfoMock.mockReset();
    for (const { fetchRemoteInfo, download } of SECTIONS) {
      fetchRemoteInfo.mockReset();
      fetchRemoteInfo.mockResolvedValue(REMOTE);
      download.mockReset();
    }
  });

  async function confirmDownload(section: string) {
    fireEvent.click(
      screen.getByRole("button", { name: `settings.${section}.download` }),
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: `settings.${section}.confirmDownload.confirm`,
      }),
    );
  }

  // Every removal failed: the backend returns the reason as `warning` and a
  // report with backups only, which must not read as a plain success.
  it.each(SECTIONS)(
    "$section warns with the reason and the backups when the cleanup failed",
    async ({ section, open, download }) => {
      download.mockResolvedValueOnce({
        status: "downloaded",
        warning: "Post-operation synchronization failed: MCP fetch: denied",
        liveCleanup: { mcpServers: [], providers: {}, backups: [BACKUP] },
      });
      open();
      await confirmDownload(section);

      await waitFor(() => expect(toastWarningMock).toHaveBeenCalledTimes(1));
      const [title, options] = toastWarningMock.mock.calls[0];
      expect(title).toBe(`settings.${section}.downloadPartialSuccess`);
      expect(options.description).toContain("MCP fetch: denied");
      expect(options.description).toContain("settings.liveCleanup.backups");
      expect(translateCalls).toContainEqual([
        "settings.liveCleanup.backups",
        { paths: BACKUP },
      ]);
      expect(toastSuccessMock).not.toHaveBeenCalled();
      expect(toastInfoMock).not.toHaveBeenCalled();
    },
  );

  it.each(SECTIONS)(
    "$section reports success and the removals without a warning",
    async ({ section, open, download }) => {
      download.mockResolvedValueOnce({
        status: "downloaded",
        liveCleanup: {
          mcpServers: ["fetch"],
          providers: {},
          backups: [BACKUP],
        },
      });
      open();
      await confirmDownload(section);

      await waitFor(() =>
        expect(toastSuccessMock).toHaveBeenCalledWith(
          `settings.${section}.downloadSuccess`,
        ),
      );
      expect(toastInfoMock).toHaveBeenCalledTimes(1);
      expect(toastWarningMock).not.toHaveBeenCalled();
    },
  );
});

describe("WebdavSyncSection sync version strings (CCS-283)", () => {
  const LOCALES = { en, zh, "zh-TW": zhTW, ja };
  const NEWER_REMOTE: RemoteSnapshotInfo = {
    deviceName: "Newer Machine",
    createdAt: "2026-12-01T00:00:00Z",
    snapshotId: "snapshot-from-a-newer-client",
    version: SYNC_PROTOCOL_VERSION + 1,
    protocolVersion: SYNC_PROTOCOL_VERSION + 1,
    dbCompatVersion: SYNC_DB_COMPAT_VERSION + 1,
    compatible: false,
    artifacts: ["db.sql"],
    layout: "current",
    remotePath: "/cc-switch-sync/v2/db-v6/default",
  };

  beforeAll(() => {
    for (const [lng, bundle] of Object.entries(LOCALES)) {
      i18n.addResourceBundle(lng, "translation", bundle, true, true);
    }
  });

  afterAll(() => {
    for (const lng of Object.keys(LOCALES)) {
      i18n.removeResourceBundle(lng, "translation");
    }
    i18n.addResourceBundle("zh", "translation", {});
    i18n.addResourceBundle("en", "translation", {});
  });

  beforeEach(() => {
    translateCalls.length = 0;
    toastErrorMock.mockReset();
    settingsApiMock.webdavSyncFetchRemoteInfo.mockReset();
    settingsApiMock.s3SyncFetchRemoteInfo.mockReset();
  });

  it.each([
    {
      section: "webdavSync",
      open: () => renderSection(baseConfig),
      fetchRemoteInfo: settingsApiMock.webdavSyncFetchRemoteInfo,
    },
    {
      section: "s3Sync",
      open: () => renderSection(undefined, { s3Config: baseS3Config }),
      fetchRemoteInfo: settingsApiMock.s3SyncFetchRemoteInfo,
    },
  ])(
    "$section names the protocol and database versions this client supports",
    async ({ section, open, fetchRemoteInfo }) => {
      fetchRemoteInfo.mockResolvedValueOnce(NEWER_REMOTE);
      open();
      const key = `settings.${section}.incompatibleVersion`;

      fireEvent.click(
        screen.getByRole("button", { name: `settings.${section}.download` }),
      );

      await waitFor(() => expect(toastErrorMock).toHaveBeenCalledWith(key));
      const params = translateCalls.find(([called]) => called === key)?.[1];
      const supported = `v${SYNC_PROTOCOL_VERSION} / db-v${SYNC_DB_COMPAT_VERSION}`;

      expect(i18n.t(key, { lng: "en", ...params })).toBe(
        `Remote data is incompatible (protocol v${SYNC_PROTOCOL_VERSION + 1}, database db-v${SYNC_DB_COMPAT_VERSION + 1}). This client supports protocol ${supported}.`,
      );
      for (const lng of Object.keys(LOCALES)) {
        const message = i18n.t(key, { lng, ...params });
        expect(message).toContain(supported);
        expect(message).not.toContain("{{");
      }
    },
  );

  it.each([
    {
      action: "upload",
      key: "settings.webdavSync.confirmUpload.legacyNotice",
      showsTargetPath: true,
    },
    {
      action: "download",
      key: "settings.webdavSync.confirmDownload.legacyNotice",
      showsTargetPath: false,
    },
  ])(
    "the $action legacy notice names the current remote layout from the constants",
    async ({ action, key, showsTargetPath }) => {
      settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValueOnce({
        ...NEWER_REMOTE,
        version: SYNC_PROTOCOL_VERSION,
        protocolVersion: SYNC_PROTOCOL_VERSION,
        dbCompatVersion: SYNC_DB_COMPAT_VERSION - 1,
        compatible: true,
        layout: "legacy",
        remotePath: "/cc-switch-sync/default",
      });
      renderSection(baseConfig);

      fireEvent.click(
        screen.getByRole("button", { name: `settings.webdavSync.${action}` }),
      );

      expect(await screen.findByText(key)).toBeInTheDocument();
      const params = translateCalls.find(([called]) => called === key)?.[1];
      const layout = `v${SYNC_REMOTE_LAYOUT_VERSION}/db-v${SYNC_DB_COMPAT_VERSION}`;
      expect(params).toEqual({ path: layout });
      for (const lng of Object.keys(LOCALES)) {
        const message = i18n.t(key, { lng, ...params });
        expect(message).toContain(layout);
        expect(message).not.toContain("{{");
        // The version path comes from the param, not from the template.
        const other = i18n.t(key, { lng, path: "v9/db-v9" });
        expect(other).toContain("v9/db-v9");
        expect(other).not.toContain(layout);
      }
      // The upload dialog also shows where this upload goes.
      expect(
        screen.queryAllByText(`/cc-switch-sync/${layout}/default`).length > 0,
      ).toBe(showsTargetPath);
    },
  );
});
