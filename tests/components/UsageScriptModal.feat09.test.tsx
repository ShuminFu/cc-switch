import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

const testScript = vi.hoisted(() => vi.fn());
const queryUsage = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({
  usageApi: { testScript, query: queryUsage },
  settingsApi: { patch: vi.fn() },
}));
vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => ({ data: { usageConfirmed: true } }),
}));
vi.mock("@/components/JsonEditor", () => ({
  default: () => <div data-testid="code-editor" />,
}));
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

import UsageScriptModal from "@/components/UsageScriptModal";
import UsageFooter from "@/components/UsageFooter";
import {
  autoQueryIntervalMs,
  clampAutoQueryInterval,
  usageScriptRunPolicy,
} from "@/lib/usageAutoQuery";

const makeProvider = (untrusted: boolean): Provider =>
  ({
    id: "p1",
    name: "Imported",
    settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://api.example" } },
    meta: {
      usage_script: {
        enabled: true,
        language: "javascript",
        code: "({ request: { url: '{{baseUrl}}' }, extractor: r => { return r } })",
        templateType: "custom",
        autoQueryInterval: 5,
        untrusted,
      },
    },
  }) as unknown as Provider;

function wrap(ui: React.ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
}

describe("usage-script hardening (FEAT-09)", () => {
  beforeEach(() => {
    testScript.mockReset();
    queryUsage.mockReset().mockResolvedValue({ success: true, data: [] });
  });

  it("marks deep-link scripts untrusted and clears the flag on save", () => {
    const onSave = vi.fn();
    wrap(
      <UsageScriptModal
        provider={makeProvider(true)}
        appId="claude"
        isOpen
        onClose={() => {}}
        onSave={onSave}
      />,
    );
    expect(screen.getByText("usageScript.untrustedNotice")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /saveConfig/ }));
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave.mock.calls[0][0].untrusted).toBeUndefined();
  });

  it("untrusted scripts never run on their own until saved", () => {
    const untrusted = usageScriptRunPolicy(makeProvider(true), true);
    expect(untrusted).toEqual({ untrusted: true, autoQueryInterval: 0 });
    expect(usageScriptRunPolicy(makeProvider(false), true)).toEqual({
      untrusted: false,
      autoQueryInterval: 5,
    });

    wrap(
      <UsageFooter
        provider={makeProvider(true)}
        providerId="p1"
        appId="claude"
        usageEnabled
        isCurrent
      />,
    );
    expect(queryUsage).not.toHaveBeenCalled();
  });

  it("trusted scripts do run", async () => {
    wrap(
      <UsageFooter
        provider={makeProvider(false)}
        providerId="p1"
        appId="claude"
        usageEnabled
        isCurrent
      />,
    );
    await waitFor(() => expect(queryUsage).toHaveBeenCalledTimes(1));
  });

  it("shows a failed test inline and how long it took", async () => {
    testScript.mockResolvedValue({ success: false, error: "HTTP 401" });
    wrap(
      <UsageScriptModal
        provider={makeProvider(false)}
        appId="claude"
        isOpen
        onClose={() => {}}
        onSave={() => {}}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /testScript/ }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("usageScript.testFailed: HTTP 401");
    expect(screen.getByTestId("usage-test-duration")).toHaveTextContent(
      "usageScript.lastTestDuration",
    );
    expect(toastMock.error).toHaveBeenCalled();
  });

  it("shows save validation errors inline", () => {
    const p = makeProvider(false);
    p.meta!.usage_script!.code = "({})";
    wrap(
      <UsageScriptModal
        provider={p}
        appId="claude"
        isOpen
        onClose={() => {}}
        onSave={() => {}}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /saveConfig/ }));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "usageScript.mustHaveReturn",
    );
  });

  it("enforces a one-minute minimum auto-query interval", () => {
    expect(clampAutoQueryInterval(0)).toBe(0);
    expect(clampAutoQueryInterval(-3)).toBe(0);
    expect(clampAutoQueryInterval(0.5)).toBe(1);
    expect(clampAutoQueryInterval(7.9)).toBe(7);
    expect(clampAutoQueryInterval(99999)).toBe(1440);
    expect(autoQueryIntervalMs(0.2)).toBe(60_000);
    expect(autoQueryIntervalMs(0)).toBe(false);
  });

  it("clamps the interval input on blur", () => {
    wrap(
      <UsageScriptModal
        provider={makeProvider(false)}
        appId="claude"
        isOpen
        onClose={() => {}}
        onSave={() => {}}
      />,
    );
    const input = screen.getByLabelText("usageScript.autoIntervalMinutes");
    fireEvent.change(input, { target: { value: "0.5" } });
    fireEvent.blur(input);
    expect(input).toHaveValue(1);
  });
});
