import { useState } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import type { BackupInfo, EnvConflict } from "@/types/env";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

const envApi = vi.hoisted(() => ({
  deleteEnvVars: vi.fn(),
  restoreEnvBackup: vi.fn(),
  checkAllEnvConflicts: vi.fn(),
  checkEnvConflicts: vi.fn(),
}));

vi.mock("@/lib/api/env", () => envApi);

// Resolve keys against the real English locale so the assertions check the
// text users see.
function translate(key: string, options?: Record<string, unknown>): string {
  const value = key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[part]
          : undefined,
      en,
    );
  if (typeof value !== "string") return key;
  return value.replace(/\{\{\s*(\w+)\s*\}\}/g, (_, name: string) =>
    String(options?.[name] ?? `{{${name}}}`),
  );
}

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translate }),
}));

const RC = "/home/u/.zshrc";

const conflict = (name: string, line: number): EnvConflict => ({
  varName: name,
  varValue: "sk-test",
  sourceType: "file",
  sourcePath: `${RC}:${line}`,
  rawLine: `export ${name}=sk-test`,
});

const staleMarker = JSON.stringify({
  code: "ENV_CONFLICT_STALE",
  context: { path: RC },
  suggestion: null,
});

const backupInfo = (conflicts: EnvConflict[]): BackupInfo => ({
  backupPath: "/home/u/.cc-switch/backups/env-backup-1.json",
  timestamp: "1",
  conflicts,
});

/**
 * The banner receives its conflicts as props: this wrapper owns them and
 * re-checks through the (mocked) API on refresh, like App does.
 */
function renderWithRefresh(initial: EnvConflict[]) {
  const onRefresh = vi.fn();
  function Harness() {
    const [conflicts, setConflicts] = useState(initial);
    onRefresh.mockImplementation(async () => {
      const all = (await envApi.checkAllEnvConflicts()) as Record<
        string,
        EnvConflict[]
      >;
      setConflicts(Object.values(all).flat());
    });
    return (
      <EnvWarningBanner
        conflicts={conflicts}
        onDismiss={vi.fn()}
        onRefresh={onRefresh}
      />
    );
  }
  render(<Harness />);
  return { onRefresh };
}

const expand = () =>
  fireEvent.click(screen.getByRole("button", { name: /View Details/ }));

const deleteSelected = async (count: number) => {
  fireEvent.click(
    screen.getByRole("button", { name: `Delete Selected (${count})` }),
  );
  const confirm = await screen.findByRole("button", { name: "Confirm Delete" });
  // Let the mocked delete and the refresh settle inside act.
  await act(async () => {
    fireEvent.click(confirm);
  });
};

describe("EnvWarningBanner", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
    envApi.deleteEnvVars.mockReset();
    envApi.restoreEnvBackup.mockReset();
    envApi.checkAllEnvConflicts.mockReset();
  });

  it("refreshes_after_failed_delete", async () => {
    const a = conflict("ANTHROPIC_API_KEY", 3);
    const b = conflict("ANTHROPIC_BASE_URL", 5);
    const movedB = conflict("ANTHROPIC_BASE_URL", 6);
    envApi.deleteEnvVars.mockRejectedValueOnce(staleMarker);
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a, movedB] });
    const { onRefresh } = renderWithRefresh([a, b]);

    expand();
    fireEvent.click(screen.getByRole("checkbox", { name: "Select All" }));
    await deleteSelected(2);

    // Settled: refreshed list shown and the delete button usable again.
    await screen.findByRole("button", { name: "Delete Selected (1)" });
    expect(screen.getByText(/\.zshrc:6/)).toBeInTheDocument();
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(envApi.checkAllEnvConflicts).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/\.zshrc:5/)).not.toBeInTheDocument();
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("prunes_selection_after_refresh", async () => {
    const a = conflict("ANTHROPIC_API_KEY", 3);
    const b = conflict("ANTHROPIC_BASE_URL", 5);
    const movedB = conflict("ANTHROPIC_BASE_URL", 6);
    envApi.deleteEnvVars.mockRejectedValueOnce(staleMarker);
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a, movedB] });
    const { onRefresh } = renderWithRefresh([a, b]);

    expand();
    fireEvent.click(screen.getByRole("checkbox", { name: "Select All" }));
    await deleteSelected(2);

    // The stale key of B is gone from the selection; A is still selected.
    expect(
      await screen.findByRole("button", { name: "Delete Selected (1)" }),
    ).toBeEnabled();
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(
      screen.getByRole("checkbox", { name: "ANTHROPIC_API_KEY" }),
    ).toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "ANTHROPIC_BASE_URL" }),
    ).not.toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Select All" }),
    ).not.toBeChecked();

    // A second delete sends only the keys that still exist, and succeeds.
    envApi.deleteEnvVars.mockResolvedValueOnce(backupInfo([a]));
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [movedB] });
    await deleteSelected(1);

    expect(
      await screen.findByRole("button", { name: "Delete Selected (0)" }),
    ).toBeDisabled();
    expect(onRefresh).toHaveBeenCalledTimes(2);
    expect(envApi.deleteEnvVars).toHaveBeenLastCalledWith([a]);
    expect(toastSuccessMock).toHaveBeenCalledWith(
      en.env.delete.success,
      expect.anything(),
    );
    expect(screen.queryByText(/\.zshrc:3/)).not.toBeInTheDocument();
  });

  it("maps_stale_conflict_code_to_localized_text", async () => {
    const a = conflict("ANTHROPIC_API_KEY", 3);
    envApi.deleteEnvVars.mockRejectedValueOnce(staleMarker);
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a] });
    renderWithRefresh([a]);

    expand();
    fireEvent.click(
      screen.getByRole("checkbox", { name: "ANTHROPIC_API_KEY" }),
    );
    await deleteSelected(1);

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    const [title, options] = toastErrorMock.mock.calls[0] as [
      string,
      { description: string },
    ];
    expect(title).toBe(en.env.delete.error);
    expect(options.description).toBe(en.env.error.staleConflict);
    expect(`${title} ${options.description}`).not.toMatch(/[一-鿿]/);
    expect(options.description).not.toContain("ENV_CONFLICT_STALE");
  });

  it("keeps the raw error text for other failures and still refreshes", async () => {
    const a = conflict("ANTHROPIC_API_KEY", 3);
    envApi.deleteEnvVars.mockRejectedValueOnce("permission denied");
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a] });
    const { onRefresh } = renderWithRefresh([a]);

    expand();
    fireEvent.click(
      screen.getByRole("checkbox", { name: "ANTHROPIC_API_KEY" }),
    );
    await deleteSelected(1);

    await waitFor(() => expect(onRefresh).toHaveBeenCalledTimes(1));
    expect(toastErrorMock).toHaveBeenCalledWith(en.env.delete.error, {
      description: "permission denied",
    });
  });
});
