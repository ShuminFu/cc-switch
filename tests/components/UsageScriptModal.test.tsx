/**
 * CCS-613: behaviour of the usage script editor, pinned before the split
 * into template editor / test runner / result preview.
 */
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import UsageScriptModal from "@/components/UsageScriptModal";
import { settingsApi, usageApi } from "@/lib/api";
import { subscriptionApi } from "@/lib/api/subscription";
import { queryKeys } from "@/lib/query/keys";
import type { Provider, UsageScript } from "@/types";

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

const copilotMock = vi.hoisted(() => ({
  copilotGetUsage: vi.fn(),
  copilotGetUsageForAccount: vi.fn(),
}));
vi.mock("@/lib/api/copilot", () => copilotMock);

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    id,
    value,
    onChange,
  }: {
    id: string;
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      data-testid={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid="usage-confirm">
        <button onClick={onConfirm}>confirm-usage</button>
        <button onClick={onCancel}>cancel-usage</button>
      </div>
    ) : null,
}));

const settingsState = vi.hoisted(() => ({ usageConfirmed: true }));
vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { ...settingsState } }),
  };
});
const acknowledgeMock = vi.hoisted(() => vi.fn());
vi.mock("@/hooks/useAcknowledgeFlag", () => ({
  useAcknowledgeFlag: () => acknowledgeMock,
}));

const claudeProvider = (
  baseUrl: string,
  meta: Provider["meta"] = {},
): Provider => ({
  id: "p1",
  name: "Relay",
  settingsConfig: {
    env: { ANTHROPIC_BASE_URL: baseUrl, ANTHROPIC_AUTH_TOKEN: "sk-secret-1" },
  },
  meta,
});

function renderModal(provider: Provider, appId = "claude" as const) {
  const client = new QueryClient();
  const onSave = vi.fn();
  const onClose = vi.fn();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  render(
    <UsageScriptModal
      provider={provider}
      appId={appId}
      isOpen
      onClose={onClose}
      onSave={onSave}
    />,
    { wrapper },
  );
  return { client, onSave, onClose };
}

const presetButton = (key: string) => screen.getByRole("button", { name: key });
const isPresetSelected = (key: string) =>
  presetButton(key).className.includes("shadow-sm");
const savedScript = (onSave: ReturnType<typeof vi.fn>) =>
  onSave.mock.calls[0][0] as UsageScript;

beforeEach(() => {
  settingsState.usageConfirmed = true;
  acknowledgeMock.mockResolvedValue(undefined);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("UsageScriptModal (CCS-613)", () => {
  it("starts a new provider on the general template, disabled", () => {
    renderModal(claudeProvider("https://relay.example.com/"));

    expect(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    ).not.toBeChecked();
    expect(
      screen.queryByText("usageScript.presetTemplate"),
    ).not.toBeInTheDocument();
  });

  it("asks for consent the first time usage queries are enabled", async () => {
    settingsState.usageConfirmed = false;
    renderModal(claudeProvider("https://relay.example.com"));

    const toggle = screen.getByRole("switch", {
      name: "usageScript.enableUsageQuery",
    });
    fireEvent.click(toggle);
    expect(screen.getByTestId("usage-confirm")).toBeInTheDocument();
    expect(toggle).not.toBeChecked();

    fireEvent.click(screen.getByText("confirm-usage"));
    await waitFor(() => expect(toggle).toBeChecked());
    expect(acknowledgeMock).toHaveBeenCalled();
    expect(isPresetSelected("usageScript.templateGeneral")).toBe(true);
    expect(
      (screen.getByTestId("usage-code") as HTMLTextAreaElement).value,
    ).toContain("{{baseUrl}}/user/balance");
  });

  it("validates the script on save and saves the template type", () => {
    const { onSave, onClose } = renderModal(
      claudeProvider("https://relay.example.com"),
    );
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );
    const code = screen.getByTestId("usage-code");

    fireEvent.change(code, { target: { value: "  " } });
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(toastMock.error).toHaveBeenCalledWith("usageScript.scriptEmpty");

    fireEvent.change(code, { target: { value: "({ request: {} })" } });
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(toastMock.error).toHaveBeenCalledWith("usageScript.mustHaveReturn", {
      duration: 5000,
    });
    expect(onSave).not.toHaveBeenCalled();

    fireEvent.change(code, { target: { value: "return 1" } });
    fireEvent.change(screen.getByLabelText(/^API Key/), {
      target: { value: "override-key" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(savedScript(onSave)).toMatchObject({
      enabled: true,
      code: "return 1",
      apiKey: "override-key",
      templateType: "general",
    });
    expect(onClose).toHaveBeenCalled();
  });

  it("shows the resolved variables in the custom template", () => {
    renderModal(
      claudeProvider("https://relay.example.com/", {
        usage_script: { enabled: true, language: "javascript", code: "x" },
      }),
    );
    fireEvent.click(presetButton("usageScript.templateCustom"));

    expect(screen.getByText("https://relay.example.com")).toBeInTheDocument();
    expect(screen.queryByText("sk-secret-1")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "apiKeyInput.show" }));
    expect(screen.getByText("sk-secret-1")).toBeInTheDocument();
    expect(
      (screen.getByTestId("usage-code") as HTMLTextAreaElement).value,
    ).toContain('url: ""');
  });

  it("detects coding plans and queries their quota", async () => {
    const quota = vi
      .spyOn(subscriptionApi, "getCodingPlanQuota")
      .mockResolvedValue({
        success: true,
        tiers: [{ name: "5h", utilization: 40 }],
      } as Awaited<ReturnType<typeof subscriptionApi.getCodingPlanQuota>>);
    const { client, onSave } = renderModal(
      claudeProvider("https://api.kimi.com/coding/v1"),
    );
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );

    expect(isPresetSelected("usageScript.templateTokenPlan")).toBe(true);
    expect(
      screen.getByRole("button", { name: "Kimi For Coding" }).className,
    ).toContain("shadow-sm");
    expect(screen.queryByTestId("usage-code")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "usageScript.format" }),
    ).toBeDisabled();

    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "usageScript.testSuccess5h: 40%",
        { duration: 3000, closeButton: true },
      ),
    );
    expect(quota).toHaveBeenCalledWith(
      "https://api.kimi.com/coding/v1",
      "sk-secret-1",
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
    );
    expect(client.getQueryData(queryKeys.usage("p1", "claude"))).toEqual({
      success: true,
      data: [
        { planName: "5h", remaining: 60, total: 100, used: 40, unit: "%" },
      ],
    });

    // Volcengine needs account AK/SK.
    fireEvent.click(screen.getByRole("button", { name: /Volcengine|火山/ }));
    fireEvent.change(screen.getByLabelText("usageScript.accessKeyId"), {
      target: { value: "AKLT1" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(savedScript(onSave)).toMatchObject({
      templateType: "token_plan",
      codingPlanProvider: "volcengine",
      accessKeyId: "AKLT1",
      code: "",
    });
  });

  it("detects balance providers and queries the balance", async () => {
    const balance = vi
      .spyOn(subscriptionApi, "getBalance")
      .mockResolvedValue({ success: false, error: "denied" } as Awaited<
        ReturnType<typeof subscriptionApi.getBalance>
      >);
    renderModal(claudeProvider("https://api.deepseek.com"));
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );

    expect(isPresetSelected("usageScript.templateBalance")).toBe(true);
    expect(screen.getByText("DeepSeek")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "usageScript.testFailed: denied",
        { duration: 5000 },
      ),
    );
    expect(balance).toHaveBeenCalledWith(
      "https://api.deepseek.com",
      "sk-secret-1",
    );
  });

  it("tests a general script through the backend and caches the result", async () => {
    const result = {
      success: true,
      data: [{ remaining: 12.5, unit: "USD" }],
    };
    const testScript = vi
      .spyOn(usageApi, "testScript")
      .mockResolvedValue(
        result as Awaited<ReturnType<typeof usageApi.testScript>>,
      );
    const { client } = renderModal(claudeProvider("https://relay.example.com"));
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );

    await waitFor(() => expect(toastMock.success).toHaveBeenCalled());
    expect(testScript.mock.calls[0][0]).toBe("p1");
    expect(testScript.mock.calls[0][1]).toBe("claude");
    expect(testScript.mock.calls[0][8]).toBe("general");
    expect(client.getQueryData(queryKeys.usage("p1", "claude"))).toEqual(
      result,
    );

    testScript.mockRejectedValue("network down");
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "usageScript.testFailed: network down",
        { duration: 5000 },
      ),
    );
  });

  it("validates timeout and interval on blur", () => {
    const { onSave } = renderModal(claudeProvider("https://relay.example.com"));
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );

    const timeout = screen.getByLabelText("usageScript.timeoutSeconds");
    fireEvent.change(timeout, { target: { value: "-3" } });
    fireEvent.blur(timeout, { target: { value: "-3" } });
    expect(toastMock.error).toHaveBeenCalledWith(
      "usageScript.timeoutCannotBeNegative",
    );

    const interval = screen.getByLabelText("usageScript.autoIntervalMinutes");
    fireEvent.change(interval, { target: { value: "5000" } });
    fireEvent.blur(interval, { target: { value: "5000" } });
    expect(toastMock.info).toHaveBeenCalledWith("usageScript.intervalAdjusted");

    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(savedScript(onSave)).toMatchObject({
      timeout: 10,
      autoQueryInterval: 1440,
    });
  });

  it("asks for approved private hosts for deep-link scripts", () => {
    const { onSave } = renderModal(
      claudeProvider("https://relay.example.com", {
        usage_script: {
          enabled: true,
          language: "javascript",
          code: "return 1",
          origin: "deeplink",
          approvedPrivateHosts: ["nas.local"],
        },
      }),
    );
    const section = screen.getByTestId("usage-private-network");
    const input = within(section).getByRole("textbox");
    expect(input).toHaveValue("nas.local");
    fireEvent.change(input, { target: { value: "nas.local, 10.0.0.2 ," } });
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(savedScript(onSave).approvedPrivateHosts).toEqual([
      "nas.local",
      "10.0.0.2",
    ]);
  });

  it("offers only the official subscription template for official providers", async () => {
    const quota = vi.spyOn(subscriptionApi, "getQuota").mockResolvedValue({
      success: true,
      tiers: [{ name: "weekly", utilization: 12.4 }],
    } as Awaited<ReturnType<typeof subscriptionApi.getQuota>>);
    renderModal({
      id: "official",
      name: "Claude Official",
      settingsConfig: { env: {} },
      category: "official",
    });
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );

    expect(isPresetSelected("usageScript.templateOfficialSubscription")).toBe(
      true,
    );
    expect(
      screen.queryByRole("button", { name: "usageScript.templateGeneral" }),
    ).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "usageScript.testSuccessweekly: 12%",
        { duration: 3000, closeButton: true },
      ),
    );
    expect(quota).toHaveBeenCalledWith("claude");
  });

  it("uses the Copilot API for Copilot providers", async () => {
    copilotMock.copilotGetUsage.mockResolvedValue({
      copilot_plan: "pro",
      quota_reset_date: "2026-12-01",
      quota_snapshots: {
        premium_interactions: { entitlement: 300, remaining: 120 },
      },
    });
    renderModal(
      claudeProvider("https://api.githubcopilot.com", {
        providerType: "github_copilot",
      }),
    );
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );

    expect(isPresetSelected("usageScript.templateCopilot")).toBe(true);
    expect(screen.getByText("usageScript.copilotAutoAuth")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() => expect(copilotMock.copilotGetUsage).toHaveBeenCalled());
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        expect.stringContaining("[pro]"),
        { duration: 3000, closeButton: true },
      ),
    );
  });

  it("formats the script with prettier", async () => {
    renderModal(claudeProvider("https://relay.example.com"));
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );
    const code = screen.getByTestId("usage-code");
    fireEvent.change(code, { target: { value: "({a:1,b:  2})" } });
    fireEvent.click(screen.getByRole("button", { name: "usageScript.format" }));

    await waitFor(() =>
      expect((code as HTMLTextAreaElement).value).toBe("({ a: 1, b: 2 });"),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "usageScript.formatSuccess",
        { duration: 1000, closeButton: true },
      ),
    );
  });

  it("opens the Volcengine key console", () => {
    const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
    renderModal(
      claudeProvider("https://ark.cn-beijing.volces.com/api/coding/v3"),
    );
    fireEvent.click(
      screen.getByRole("switch", { name: "usageScript.enableUsageQuery" }),
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: /console\.volcengine\.com\/iam\/keymanage/,
      }),
    );
    expect(open).toHaveBeenCalledWith(
      "https://console.volcengine.com/iam/keymanage",
    );
  });
});
