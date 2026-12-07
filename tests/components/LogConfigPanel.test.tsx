import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { LogConfigPanel } from "@/components/settings/LogConfigPanel";
import { server } from "../msw/server";

const toastSuccessMock = vi.hoisted(() => vi.fn());
const toastErrorMock = vi.hoisted(() => vi.fn());
const copyTextMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@/lib/clipboard", () => ({
  copyText: (...args: unknown[]) => copyTextMock(...args),
}));

const TAURI = "http://tauri.local";

const REPORT = [
  "## CC Switch diagnostics",
  "",
  "- Version: 9.9.9",
  "| claude | 2 | Relay | custom | anthropic | https://api.example.com |",
].join("\n");

const renderPanel = async () => {
  render(<LogConfigPanel />);
  return await screen.findByRole("button", {
    name: "settings.logs.openFolder",
  });
};

describe("LogConfigPanel", () => {
  it("opens the log folder", async () => {
    let calls = 0;
    server.use(
      http.post(`${TAURI}/open_log_folder`, () => {
        calls += 1;
        return HttpResponse.json(true);
      }),
    );

    fireEvent.click(await renderPanel());

    await waitFor(() => expect(calls).toBe(1));
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("reports a failure to open the log folder", async () => {
    server.use(
      http.post(`${TAURI}/open_log_folder`, () =>
        HttpResponse.json("打开文件夹失败: denied", { status: 500 }),
      ),
    );

    fireEvent.click(await renderPanel());

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalled());
    expect(toastErrorMock.mock.calls[0][1]).toEqual({
      description: expect.stringContaining("denied"),
    });
  });

  it("shows the diagnostics report and copies exactly that text", async () => {
    let reportCalls = 0;
    server.use(
      http.post(`${TAURI}/get_diagnostics_report`, () => {
        reportCalls += 1;
        return HttpResponse.json(REPORT);
      }),
    );
    copyTextMock.mockResolvedValue(undefined);

    await renderPanel();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.logs.diagnostics" }),
    );

    const textarea = await screen.findByRole("textbox", {
      name: "settings.logs.diagnostics",
    });
    await waitFor(() => expect(textarea).toHaveValue(REPORT));
    expect(textarea).toHaveAttribute("readonly");
    expect(reportCalls).toBe(1);

    fireEvent.click(screen.getByRole("button", { name: "common.copy" }));

    await waitFor(() => expect(copyTextMock).toHaveBeenCalledWith(REPORT));
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.logs.diagnosticsCopied",
        expect.anything(),
      ),
    );
  });

  it("closes the dialog with an error toast when the report fails", async () => {
    server.use(
      http.post(`${TAURI}/get_diagnostics_report`, () =>
        HttpResponse.json("生成诊断信息失败: boom", { status: 500 }),
      ),
    );

    await renderPanel();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.logs.diagnostics" }),
    );

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalled());
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(copyTextMock).not.toHaveBeenCalled();
  });
});
