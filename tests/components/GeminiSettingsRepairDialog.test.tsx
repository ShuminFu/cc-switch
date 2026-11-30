import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  diagnoseGeminiSettings: vi.fn(),
  resetGeminiSettings: vi.fn(),
  openConfigFolder: vi.fn(),
}));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return { ...actual, settingsApi: { ...actual.settingsApi, ...api } };
});
vi.mock("sonner", () => ({ toast: toastMock }));

import { GeminiSettingsRepairDialog } from "@/components/providers/GeminiSettingsRepairDialog";
import {
  isGeminiSettingsInvalidError,
  requestGeminiSettingsRepair,
} from "@/lib/geminiSettingsRepair";

const broken = {
  path: "/home/u/.gemini/settings.json",
  exists: true,
  valid: false,
  message: "expected value",
  line: 4,
  column: 8,
};

beforeEach(() => {
  vi.clearAllMocks();
  api.diagnoseGeminiSettings.mockResolvedValue(broken);
});

describe("GeminiSettingsRepairDialog (CCS-411)", () => {
  it("recognises the backend error code", () => {
    expect(
      isGeminiSettingsInvalidError(
        "[gemini.settings.invalid] Gemini 配置文件 … (Gemini settings file …)",
      ),
    ).toBe(true);
    expect(isGeminiSettingsInvalidError("[mcp.invalid] x")).toBe(false);
  });

  it("is not handled when no dialog is mounted", () => {
    expect(requestGeminiSettingsRepair()).toBe(false);
  });

  it("shows the parse error with line and column", async () => {
    render(<GeminiSettingsRepairDialog />);
    let handled = false;
    act(() => {
      handled = requestGeminiSettingsRepair();
    });
    expect(handled).toBe(true);
    expect(
      await screen.findByTestId("gemini-settings-parse-error"),
    ).toHaveTextContent("expected value");
    expect(
      screen.getByText("geminiConfig.settingsRepair.position"),
    ).toBeInTheDocument();
    expect(screen.getByText(broken.path)).toBeInTheDocument();
  });

  it("opens the file location", async () => {
    render(<GeminiSettingsRepairDialog />);
    act(() => {
      requestGeminiSettingsRepair();
    });
    fireEvent.click(
      await screen.findByText("geminiConfig.settingsRepair.openLocation"),
    );
    await waitFor(() =>
      expect(api.openConfigFolder).toHaveBeenCalledWith("gemini"),
    );
  });

  it("resets through the backup-first command and closes", async () => {
    api.resetGeminiSettings.mockResolvedValue(
      "/home/u/.gemini/settings.json.invalid-1.bak",
    );
    render(<GeminiSettingsRepairDialog />);
    act(() => {
      requestGeminiSettingsRepair();
    });
    fireEvent.click(
      await screen.findByText("geminiConfig.settingsRepair.reset"),
    );
    await waitFor(() => expect(api.resetGeminiSettings).toHaveBeenCalled());
    await waitFor(() => expect(toastMock.success).toHaveBeenCalled());
    await waitFor(() =>
      expect(
        screen.queryByText("geminiConfig.settingsRepair.title"),
      ).not.toBeInTheDocument(),
    );
  });

  it("keeps the dialog open when the reset fails", async () => {
    api.resetGeminiSettings.mockRejectedValue(new Error("backup failed"));
    render(<GeminiSettingsRepairDialog />);
    act(() => {
      requestGeminiSettingsRepair();
    });
    fireEvent.click(
      await screen.findByText("geminiConfig.settingsRepair.reset"),
    );
    await waitFor(() => expect(toastMock.error).toHaveBeenCalled());
    expect(
      screen.getByText("geminiConfig.settingsRepair.title"),
    ).toBeInTheDocument();
  });

  it("cancel closes without touching the file", async () => {
    render(<GeminiSettingsRepairDialog />);
    act(() => {
      requestGeminiSettingsRepair();
    });
    fireEvent.click(await screen.findByText("common.cancel"));
    await waitFor(() =>
      expect(
        screen.queryByText("geminiConfig.settingsRepair.title"),
      ).not.toBeInTheDocument(),
    );
    expect(api.resetGeminiSettings).not.toHaveBeenCalled();
  });
});
