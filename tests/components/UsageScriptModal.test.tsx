import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";

const usageApi = vi.hoisted(() => ({ testScript: vi.fn() }));
const settingsApi = vi.hoisted(() => ({ patch: vi.fn() }));
const toast = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ usageApi, settingsApi }));
vi.mock("@/lib/api/copilot", () => ({
  copilotGetUsage: vi.fn(),
  copilotGetUsageForAccount: vi.fn(),
}));
vi.mock("@/lib/query", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  useSettingsQuery: () => ({ data: { usageConfirmed: true } }),
}));
vi.mock("@/hooks/useDarkMode", () => ({ useDarkMode: () => false }));
vi.mock("sonner", () => ({ toast }));
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (v: string) => void;
  }) => (
    <textarea
      aria-label="usage-code"
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import UsageScriptModal from "@/components/UsageScriptModal";
import type { Provider } from "@/types";
import { usageKeys } from "@/lib/query/usage";

const provider = {
  id: "p1",
  name: "Example",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://api.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-1",
    },
  },
  meta: {
    usage_script: {
      enabled: true,
      language: "javascript",
      code: "({ request: { url: '{{baseUrl}}/usage' }, extractor: (r) => { return r; } })",
      templateType: "custom",
      timeout: 10,
    },
  },
} as unknown as Provider;

function renderModal() {
  const client = createTestQueryClient();
  const onSave = vi.fn();
  const onClose = vi.fn();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  render(
    <UsageScriptModal
      provider={provider}
      appId="claude"
      isOpen
      onClose={onClose}
      onSave={onSave}
    />,
    { wrapper },
  );
  return { client, onSave, onClose };
}

describe("UsageScriptModal (INFRA-12)", () => {
  beforeEach(() => {
    usageApi.testScript.mockReset();
    Object.values(toast).forEach((fn) => fn.mockReset());
  });

  it("saves the script with its template type and closes", () => {
    const { onSave, onClose } = renderModal();
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({ enabled: true, templateType: "custom" }),
    );
    expect(onClose).toHaveBeenCalled();
  });

  it("refuses to save an enabled script without a return statement", () => {
    const { onSave } = renderModal();
    fireEvent.change(screen.getByLabelText("usage-code"), {
      target: { value: "({ request: {} })" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.saveConfig" }),
    );
    expect(toast.error).toHaveBeenCalledWith("usageScript.mustHaveReturn", {
      duration: 5000,
    });
    expect(onSave).not.toHaveBeenCalled();
  });

  it("test run calls the backend and caches a successful result", async () => {
    const result = {
      success: true,
      data: [{ planName: "Pro", remaining: 12, unit: "USD" }],
    };
    usageApi.testScript.mockResolvedValue(result);
    const { client } = renderModal();

    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() => expect(toast.success).toHaveBeenCalled());
    expect(usageApi.testScript).toHaveBeenCalledWith(
      "p1",
      "claude",
      expect.stringContaining("return r"),
      10,
      undefined,
      undefined,
      undefined,
      undefined,
      "custom",
    );
    expect(client.getQueryData(usageKeys.script("p1", "claude"))).toEqual(
      result,
    );
  });

  it("reports a failing test run, including bare-string rejections", async () => {
    usageApi.testScript.mockRejectedValue("connection reset");
    renderModal();
    fireEvent.click(
      screen.getByRole("button", { name: "usageScript.testScript" }),
    );
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "usageScript.testFailed: connection reset",
        {
          duration: 5000,
        },
      ),
    );
  });
});
