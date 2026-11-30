import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import { DatabaseUpgrade } from "@/components/DatabaseUpgrade";
import * as TerminalIcons from "@/components/icons/TerminalIcons";
import type { EnvConflict } from "@/types/env";
import { mockCommand } from "../utils/mockCommand";
import { emitTauriEvent } from "../msw/tauriMocks";

const i18nMock = vi.hoisted(() => {
  const value = {
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "count" in opts ? `${key}:${opts.count}` : key,
    i18n: { language: "en" },
  };
  return { useTranslation: () => value };
});
vi.mock("react-i18next", () => i18nMock);

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("@/lib/toast", () => ({ toast: toastMock }));

const exitMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-process", () => ({ exit: exitMock }));

const conflicts: EnvConflict[] = [
  {
    varName: "ANTHROPIC_API_KEY",
    varValue: "sk-1",
    sourceType: "file",
    sourcePath: "/home/u/.zshrc:12",
  },
  {
    varName: "OPENAI_API_KEY",
    varValue: "sk-2",
    sourceType: "system",
    sourcePath: "HKEY_CURRENT_USER\\Environment",
  },
  {
    varName: "GEMINI_API_KEY",
    varValue: "sk-3",
    sourceType: "system",
    sourcePath: "HKEY_LOCAL_MACHINE\\Env",
  },
];

describe("EnvWarningBanner", () => {
  it("renders nothing without conflicts", () => {
    const { container } = render(
      <EnvWarningBanner
        conflicts={[]}
        onDismiss={vi.fn()}
        onDeleted={vi.fn()}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("lists conflicts and deletes the selected ones", async () => {
    const calls = mockCommand("delete_env_vars", {
      backupPath: "/tmp/backup.json",
      timestamp: "now",
      conflicts: [],
    });
    const onDismiss = vi.fn();
    const onDeleted = vi.fn();
    render(
      <EnvWarningBanner
        conflicts={conflicts}
        onDismiss={onDismiss}
        onDeleted={onDeleted}
      />,
    );
    expect(screen.getByText("env.warning.description:3")).toBeInTheDocument();
    fireEvent.click(screen.getByText("env.actions.expand"));
    expect(screen.getByText("ANTHROPIC_API_KEY")).toBeInTheDocument();
    expect(screen.getByText(/env.source.userRegistry/)).toBeInTheDocument();
    expect(screen.getByText(/env.source.systemRegistry/)).toBeInTheDocument();
    expect(screen.getByText(/\.zshrc:12/)).toBeInTheDocument();

    const boxes = screen.getAllByRole("checkbox");
    fireEvent.click(boxes[0]); // select all
    fireEvent.click(boxes[0]); // clear all
    fireEvent.click(boxes[1]); // first conflict
    fireEvent.click(screen.getByText("env.actions.clearSelection"));
    fireEvent.click(boxes[1]);
    fireEvent.click(screen.getByText(/env.actions.deleteSelected/));
    const confirm = await screen.findAllByRole("button", {
      name: "env.confirm.confirm",
    });
    fireEvent.click(confirm[confirm.length - 1]);

    await waitFor(() => expect(onDeleted).toHaveBeenCalled());
    expect(calls[0].conflicts).toEqual([conflicts[0]]);
    expect(toastMock.success).toHaveBeenCalled();

    fireEvent.click(screen.getByText("env.actions.collapse"));
    fireEvent.click(screen.getByLabelText("common.close"));
    expect(onDismiss).toHaveBeenCalled();
  });

  it("reports a failed deletion", async () => {
    mockCommand("delete_env_vars", new Error("denied"));
    const onDeleted = vi.fn();
    render(
      <EnvWarningBanner
        conflicts={conflicts}
        onDismiss={vi.fn()}
        onDeleted={onDeleted}
      />,
    );
    fireEvent.click(screen.getByText("env.actions.expand"));
    fireEvent.click(screen.getAllByRole("checkbox")[0]);
    fireEvent.click(screen.getByText(/env.actions.deleteSelected/));
    const confirm = await screen.findAllByRole("button", {
      name: "env.confirm.confirm",
    });
    fireEvent.click(confirm[confirm.length - 1]);
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "env.delete.error",
        expect.anything(),
      ),
    );
    expect(onDeleted).not.toHaveBeenCalled();
  });
});

describe("DatabaseUpgrade", () => {
  const payload = {
    path: "/home/u/.cc-switch/cc-switch.db",
    db_version: 30,
    supported_version: 21,
  };

  it("offers the available update and shows download progress", async () => {
    mockCommand("check_app_update_available", "3.18.0");
    mockCommand("install_update_and_restart", () => {
      emitTauriEvent("update-download-progress", {
        downloaded: 5 * 1024 * 1024,
        total: 10 * 1024 * 1024,
      });
      return true;
    });
    render(<DatabaseUpgrade payload={payload} />);
    expect(await screen.findByText("dbUpgrade.upgradeNow")).toBeInTheDocument();
    expect(screen.getByText(/cc-switch\.db/)).toBeInTheDocument();
    fireEvent.click(screen.getByText("dbUpgrade.upgradeNow"));
    await waitFor(() =>
      expect(document.body.textContent).toMatch(
        /dbUpgrade.downloading|dbUpgrade.preparing/,
      ),
    );
  });

  it("explains an incompatible database when no update exists", async () => {
    mockCommand("check_app_update_available", null);
    const opened = mockCommand("open_external", null);
    const folder = mockCommand("open_app_config_folder", null);
    render(<DatabaseUpgrade payload={payload} />);
    expect(
      await screen.findByText("dbUpgrade.incompatibleTitle"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("dbUpgrade.openReleases"));
    fireEvent.click(screen.getByText("dbUpgrade.openConfigDir"));
    fireEvent.click(screen.getByText("dbUpgrade.quit"));
    await waitFor(() => expect(opened.length).toBe(1));
    expect(folder.length).toBe(1);
    expect(exitMock).toHaveBeenCalledWith(0);
  });

  it("shows the error and offers a retry", async () => {
    mockCommand("check_app_update_available", new Error("offline"));
    mockCommand("install_update_and_restart", new Error("signature mismatch"));
    render(<DatabaseUpgrade payload={{ error: "too new" }} />);
    fireEvent.click(await screen.findByText("dbUpgrade.upgradeNow"));
    expect(await screen.findByText("dbUpgrade.retry")).toBeInTheDocument();
    expect(document.body.textContent).toContain("signature mismatch");
  });

  it("falls back to incompatible when the update vanished", async () => {
    mockCommand("check_app_update_available", "3.18.0");
    mockCommand("install_update_and_restart", false);
    render(<DatabaseUpgrade payload={payload} />);
    fireEvent.click(await screen.findByText("dbUpgrade.upgradeNow"));
    expect(
      await screen.findByText("dbUpgrade.incompatibleTitle"),
    ).toBeInTheDocument();
  });
});

describe("TerminalIcons", () => {
  it.each(Object.entries(TerminalIcons))("%s renders an svg", (_n, Icon) => {
    const Component = Icon as (p: { className?: string }) => JSX.Element;
    const { container } = render(<Component className="h-4" />);
    expect(container.querySelector("svg")).toHaveClass("h-4");
  });
});
