import { renderHook, waitFor } from "@testing-library/react";
import i18n from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { createQueryWrapper } from "../utils/queryWrapper";
import { emitTauriEvent } from "../msw/tauriMocks";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();
const invokeMock = vi.fn();
const updateTrayMenuMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

vi.mock("@/lib/tauri", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    providersApi: {
      ...actual.providersApi,
      updateTrayMenu: () => updateTrayMenuMock(),
    },
  };
});

vi.mock("@/hooks/useUsageCacheBridge", () => ({
  useUsageCacheBridge: () => undefined,
}));
vi.mock("@/hooks/useProxyEventBridge", () => ({
  useProxyEventBridge: () => undefined,
}));

const migrationResults = (migrated: boolean, skills: unknown) => {
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "get_migration_result") return migrated;
    if (command === "get_skills_migration_result") return skills;
    return undefined;
  });
};

const renderBridges = (refetchProviders = vi.fn().mockResolvedValue(null)) => {
  const { queryClient, wrapper } = createQueryWrapper();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const view = renderHook(
    () => useAppEventBridges({ activeApp: "claude", refetchProviders }),
    { wrapper },
  );
  return { ...view, invalidateSpy, refetchProviders };
};

describe("useAppEventBridges", () => {
  beforeEach(() => {
    migrationResults(false, null);
    updateTrayMenuMock.mockResolvedValue(true);
  });

  it("shows the startup migration notices", async () => {
    migrationResults(true, { count: 3 });
    const { invalidateSpy } = renderBridges();

    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        i18n.t("migration.success"),
        {
          closeButton: true,
        },
      ),
    );
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith("migration.skillsSuccess", {
        closeButton: true,
      }),
    );
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["skills"] });
  });

  it("reports a failed skills migration", async () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    migrationResults(false, { count: 0, error: "boom" });
    renderBridges();

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        i18n.t("migration.skillsFailed"),
        {
          description: i18n.t("migration.skillsFailedDescription"),
          closeButton: true,
        },
      ),
    );
    expect(toastSuccessMock).not.toHaveBeenCalled();
    consoleSpy.mockRestore();
  });

  it("ignores migration check failures", async () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockRejectedValue(new Error("offline"));
    renderBridges();

    await waitFor(() => expect(consoleSpy).toHaveBeenCalledTimes(2));
    expect(toastErrorMock).not.toHaveBeenCalled();
    consoleSpy.mockRestore();
  });

  it("refetches providers only for the active app", async () => {
    const { refetchProviders } = renderBridges();

    await waitFor(() => {
      emitTauriEvent("provider-switched", { appType: "claude" });
      expect(refetchProviders).toHaveBeenCalledTimes(1);
    });
    emitTauriEvent("provider-switched", { appType: "codex" });
    expect(refetchProviders).toHaveBeenCalledTimes(1);
  });

  it("toasts only on automatic sync errors", async () => {
    const { invalidateSpy } = renderBridges();

    await waitFor(() => {
      emitTauriEvent("webdav-sync-status-updated", {
        source: "auto",
        status: "error",
        error: "timeout",
      });
      expect(toastErrorMock).toHaveBeenCalledWith(
        i18n.t("settings.webdavSync.autoSyncFailedToast", { error: "timeout" }),
      );
    });
    toastErrorMock.mockClear();

    emitTauriEvent("s3-sync-status-updated", null);
    emitTauriEvent("s3-sync-status-updated", {
      source: "manual",
      status: "error",
    });
    await waitFor(() =>
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["settings"] }),
    );
    expect(toastErrorMock).not.toHaveBeenCalled();

    emitTauriEvent("s3-sync-status-updated", {
      source: "auto",
      status: "error",
    });
    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        i18n.t("settings.s3Sync.autoSyncFailedToast", {
          error: i18n.t("common.unknown"),
        }),
      ),
    );
  });

  it("refreshes caches after profile and universal provider events", async () => {
    const { invalidateSpy } = renderBridges();

    await waitFor(() => {
      emitTauriEvent("profile-applied", {});
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["profiles"] });
    });
    await waitFor(() =>
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ["providers", "claude-desktop"],
      }),
    );

    emitTauriEvent("universal-provider-synced", {});
    await waitFor(() => expect(updateTrayMenuMock).toHaveBeenCalled());
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["providers"] });
  });

  it("logs tray menu refresh failures", async () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    updateTrayMenuMock.mockRejectedValue(new Error("tray"));
    renderBridges();

    await waitFor(() => {
      emitTauriEvent("universal-provider-synced", {});
      expect(consoleSpy).toHaveBeenCalledWith(
        "[App] Failed to update tray menu",
        expect.any(Error),
      );
    });
    consoleSpy.mockRestore();
  });

  it("warns when the proxy routes to an official provider", async () => {
    renderBridges();

    await waitFor(() => {
      emitTauriEvent("proxy-official-warning", {
        appType: "claude",
        providerName: "Official",
      });
      expect(toastWarningMock).toHaveBeenCalledWith(
        i18n.t("notifications.proxyOfficialWarning", { name: "Official" }),
        { duration: 8000 },
      );
    });
  });
});
