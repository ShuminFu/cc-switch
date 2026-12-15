import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import i18n from "i18next";
import { toast } from "sonner";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CommandError } from "@/lib/api/invoke";

/**
 * CCS-184: install/update locks must survive an AboutSection remount, so a
 * second click cannot start a concurrent global npm/pip run.
 */

const hoisted = vi.hoisted(() => {
  let resolveRun: (() => void) | null = null;
  const runToolLifecycleAction = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        resolveRun = resolve;
      }),
  );
  const tool = (name: string) => ({
    name,
    version: null,
    latest_version: "1.0.0",
    error: null,
    installed_but_broken: false,
    env_type: "linux",
    wsl_distro: null,
  });
  return {
    runToolLifecycleAction,
    resolveRun: () => resolveRun?.(),
    getToolVersions: vi.fn(async (names?: string[]) =>
      (names ?? []).map((name) => tool(name)),
    ),
  };
});

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    settingsApi: {
      ...actual.settingsApi,
      getToolVersions: hoisted.getToolVersions,
      runToolLifecycleAction: hoisted.runToolLifecycleAction,
      probeToolInstallations: vi.fn(async () => []),
      openExternal: vi.fn(),
    },
  };
});

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn(async () => "1.0.0"),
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

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

import {
  AboutSection,
  resetToolLifecycleLocksForTests,
} from "@/components/settings/AboutSection";

const installButtons = () =>
  screen.getAllByRole("button", { name: "settings.toolInstall" });

describe("AboutSection lifecycle locks (CCS-184)", () => {
  afterEach(() => {
    hoisted.resolveRun();
    resetToolLifecycleLocksForTests();
  });

  it("keeps buttons disabled across a remount until the run resolves", async () => {
    const first = render(<AboutSection isPortable={false} />);
    await waitFor(() => expect(installButtons().length).toBeGreaterThan(1));
    expect(
      installButtons().every((b) => !(b as HTMLButtonElement).disabled),
    ).toBe(true);

    fireEvent.click(installButtons()[0]);
    await waitFor(() =>
      expect(hoisted.runToolLifecycleAction).toHaveBeenCalledTimes(1),
    );

    first.unmount();
    render(<AboutSection isPortable={false} />);
    await waitFor(() => expect(installButtons().length).toBeGreaterThan(1));

    for (const button of installButtons()) {
      expect(button).toBeDisabled();
    }

    // Even a click that reaches the handler must not start a second run.
    fireEvent.click(installButtons()[1]);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(hoisted.runToolLifecycleAction).toHaveBeenCalledTimes(1);

    await act(async () => {
      hoisted.resolveRun();
    });

    await waitFor(() => {
      for (const button of installButtons()) {
        expect(button).not.toBeDisabled();
      }
    });
  });
});

describe("AboutSection lifecycle timeout (CCS-261)", () => {
  afterEach(() => {
    resetToolLifecycleLocksForTests();
  });

  it("explains a run that was stopped at its deadline", async () => {
    i18n.addResourceBundle(
      "zh",
      "translation",
      {
        settings: {
          toolActionTimedOut: "stopped after {{minutes}} min",
        },
      },
      true,
      true,
    );
    hoisted.runToolLifecycleAction.mockImplementationOnce(() =>
      Promise.reject(
        new CommandError("run_tool_lifecycle_action", "backend text", {
          cause: {
            code: "localized",
            key: "settings.toolActionTimedOut",
            params: { minutes: "15" },
            message: "backend text",
          },
        }),
      ),
    );
    render(<AboutSection isPortable={false} />);
    await waitFor(() => expect(installButtons().length).toBeGreaterThan(1));

    fireEvent.click(installButtons()[0]);

    await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));
    expect(toast.error).toHaveBeenCalledWith(
      "settings.toolActionFailed",
      expect.objectContaining({ description: "stopped after 15 min" }),
    );
  });
});
