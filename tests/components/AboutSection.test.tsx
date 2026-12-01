import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@testing-library/jest-dom";
import { AboutSection } from "@/components/settings/AboutSection";

const toastSuccessMock = vi.fn();
const toastWarningMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: vi.fn(),
    warning: (...args: unknown[]) => toastWarningMock(...args),
    info: vi.fn(),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && "count" in options ? `${key}:${options.count}` : key,
  }),
}));

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("3.17.0"),
}));

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => ({
    hasUpdate: false,
    updateInfo: null,
    checkUpdate: vi.fn(),
    resetDismiss: vi.fn(),
    isChecking: false,
  }),
}));

const { settingsApiMock } = vi.hoisted(() => ({
  settingsApiMock: {
    getToolVersions: vi.fn(),
    probeToolInstallations: vi.fn(),
    runToolLifecycleAction: vi.fn(),
    previewToolLifecycleCommand: vi.fn(),
    openExternal: vi.fn(),
    checkUpdates: vi.fn(),
    installUpdateAndRestart: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({ settingsApi: settingsApiMock }));

const tool = (
  name: string,
  version: string | null,
  latest: string | null,
): Record<string, unknown> => ({
  name,
  version,
  latest_version: latest,
  error: version ? null : "not found",
  installed_but_broken: false,
  env_type: "linux",
  wsl_distro: null,
});

let codexVersion = "1.0.0";

describe("AboutSection tool manager", () => {
  beforeEach(() => {
    codexVersion = "1.0.0";
    toastSuccessMock.mockReset();
    toastWarningMock.mockReset();
    settingsApiMock.getToolVersions.mockReset();
    settingsApiMock.probeToolInstallations.mockReset();
    settingsApiMock.runToolLifecycleAction.mockReset();
    settingsApiMock.previewToolLifecycleCommand.mockReset();
    settingsApiMock.previewToolLifecycleCommand.mockImplementation(
      async (tools: string[], action: string) =>
        action === "install"
          ? {
              command:
                "bash -c 'curl -fsSL https://raw.githubusercontent.com/x/y/0123456789abcdef0123456789abcdef01234567/install.sh'",
              sources: ["raw.githubusercontent.com"],
            }
          : { command: `npm i -g ${tools[0]}@latest`, sources: [] },
    );
    settingsApiMock.getToolVersions.mockImplementation(
      async (tools: string[]) =>
        tools.map((name) =>
          name === "codex"
            ? tool("codex", codexVersion, "2.0.0")
            : name === "gemini"
              ? tool("gemini", null, "0.9.0")
              : tool(name, "1.0.0", "1.0.0"),
        ),
    );
    settingsApiMock.probeToolInstallations.mockResolvedValue([]);
    settingsApiMock.runToolLifecycleAction.mockImplementation(async () => {
      codexVersion = "2.0.0";
    });
  });

  it("loads every tool, then updates an outdated one", async () => {
    render(<AboutSection isPortable={false} />);

    expect(await screen.findByText("v3.17.0")).toBeInTheDocument();
    await waitFor(() => {
      expect(settingsApiMock.getToolVersions).toHaveBeenCalledTimes(7);
    });
    expect(
      await screen.findByRole("button", { name: /settings.updateAllTools:1/ }),
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "settings.toolInstall" }),
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "settings.toolUpdate" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.runToolLifecycleAction).toHaveBeenCalledWith(
        ["codex"],
        "update",
        {},
      );
    });
    expect(settingsApiMock.probeToolInstallations).toHaveBeenCalledWith([
      "codex",
    ]);
    await waitFor(() => {
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.toolActionDone:1",
        { closeButton: true },
      );
    });
    expect(
      await screen.findByRole("button", { name: /settings.updateAllTools:0/ }),
    ).toBeDisabled();
  });

  it("warns when an update leaves the version unchanged", async () => {
    settingsApiMock.runToolLifecycleAction.mockResolvedValue(undefined);
    render(<AboutSection isPortable={false} />);

    fireEvent.click(
      await screen.findByRole("button", {
        name: /settings.refresh|common.refresh/,
      }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "settings.toolUpdate" }),
    );

    await waitFor(() => {
      expect(toastWarningMock).toHaveBeenCalledWith(
        "settings.toolActionVersionUnchangedTitle",
        expect.objectContaining({
          description: "settings.toolActionVersionUnchanged",
        }),
      );
    });
  });

  it("SEC-11: shows the exact install command and its source before running", async () => {
    render(<AboutSection isPortable={false} />);

    fireEvent.click(
      await screen.findByRole("button", { name: "settings.toolInstall" }),
    );

    const preview = await screen.findByTestId("tool-command-preview");
    expect(preview).toHaveTextContent("install.sh");
    expect(screen.getByText("raw.githubusercontent.com")).toBeInTheDocument();
    // Nothing runs until the user confirms.
    expect(settingsApiMock.runToolLifecycleAction).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: "settings.toolInstallConfirm.run" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.runToolLifecycleAction).toHaveBeenCalledWith(
        ["gemini"],
        "install",
        {},
      );
    });
  });

  it("SEC-11: cancelling the install confirmation runs nothing", async () => {
    render(<AboutSection isPortable={false} />);
    fireEvent.click(
      await screen.findByRole("button", { name: "settings.toolInstall" }),
    );
    await screen.findByTestId("tool-command-preview");
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() => {
      expect(screen.queryByTestId("tool-command-preview")).toBeNull();
    });
    expect(settingsApiMock.runToolLifecycleAction).not.toHaveBeenCalled();
  });
});
