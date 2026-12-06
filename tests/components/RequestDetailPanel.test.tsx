import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { RequestDetailPanel } from "@/components/usage/RequestDetailPanel";
import type { RequestLog } from "@/types/usage";

const tMock = vi.hoisted(() =>
  vi.fn((key: string, options?: unknown) =>
    options &&
    typeof options === "object" &&
    typeof (options as { defaultValue?: unknown }).defaultValue === "string"
      ? (options as { defaultValue: string }).defaultValue
      : key,
  ),
);

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: tMock,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

const makeLog = (overrides: Partial<RequestLog> = {}): RequestLog => ({
  requestId: "req-42",
  providerId: "provider-1",
  providerName: "Provider One",
  appType: "claude",
  model: "claude-sonnet-test",
  costMultiplier: "1",
  inputTokens: 1234,
  outputTokens: 56,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  inputCostUsd: "0.001",
  outputCostUsd: "0.002",
  cacheReadCostUsd: "0",
  cacheCreationCostUsd: "0",
  totalCostUsd: "0.003",
  isStreaming: true,
  latencyMs: 2500,
  firstTokenMs: 1200,
  statusCode: 200,
  createdAt: 1_710_000_000,
  dataSource: "proxy",
  ...overrides,
});

describe("RequestDetailPanel", () => {
  it("renders error message for failed request", () => {
    const message =
      'upstream returned 502: {"error":{"type":"overloaded_error","message":"Overloaded"}}';
    render(
      <RequestDetailPanel
        log={makeLog({ statusCode: 502, errorMessage: message })}
        onClose={() => {}}
      />,
    );

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText("usage.errorMessage")).toBeInTheDocument();
    const pre = within(dialog).getByText(message);
    expect(pre.tagName).toBe("PRE");
    expect(pre).toHaveClass("whitespace-pre-wrap", "break-all");
    // Status badge uses dark-mode-safe tints.
    expect(within(dialog).getByText("502")).toHaveClass(
      "text-red-700",
      "dark:text-red-300",
    );
  });

  it("does not render an error box for a successful request", () => {
    render(<RequestDetailPanel log={makeLog()} onClose={() => {}} />);

    expect(screen.queryByText("usage.errorMessage")).not.toBeInTheDocument();
    expect(screen.getByText("200")).toHaveClass(
      "text-emerald-700",
      "dark:text-emerald-300",
    );
  });

  it("formats numbers with app locale", () => {
    render(<RequestDetailPanel log={makeLog()} onClose={() => {}} />);

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText("1,234")).toBeInTheDocument();
    // total = fresh input + output
    expect(within(dialog).getByText("1,290")).toBeInTheDocument();
    expect(within(dialog).getByText("2,500 ms")).toBeInTheDocument();
    expect(within(dialog).getByText("$0.003000")).toBeInTheDocument();
  });

  it("shows TTFT, stream mode and data source", () => {
    render(
      <RequestDetailPanel
        log={makeLog({
          isStreaming: false,
          firstTokenMs: undefined,
          durationMs: 3100,
          dataSource: "codex_session",
        })}
        onClose={() => {}}
      />,
    );

    const dialog = screen.getByRole("dialog");
    expect(
      within(dialog).getByText("usage.firstTokenLatency"),
    ).toBeInTheDocument();
    expect(within(dialog).getByText("--")).toBeInTheDocument();
    expect(within(dialog).getByText("usage.duration")).toBeInTheDocument();
    expect(within(dialog).getByText("3,100 ms")).toBeInTheDocument();
    expect(within(dialog).getByText("usage.nonStream")).toBeInTheDocument();
    // Looked up under usage.dataSource.*; the mock has no translations, so
    // the raw id is the defaultValue fallback.
    expect(tMock).toHaveBeenCalledWith("usage.dataSource.codex_session", {
      defaultValue: "codex_session",
    });
    expect(within(dialog).getByText("codex_session")).toBeInTheDocument();
  });

  it("has title, description and a close button that calls onClose", () => {
    const onClose = vi.fn();
    render(<RequestDetailPanel log={makeLog()} onClose={onClose} />);

    const dialog = screen.getByRole("dialog", { name: "usage.requestDetail" });
    expect(dialog).toHaveAccessibleDescription(
      expect.stringContaining("claude-sonnet-test"),
    );

    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.close" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("closes on Escape", () => {
    const onClose = vi.fn();
    render(<RequestDetailPanel log={makeLog()} onClose={onClose} />);

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
