import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import UsageScriptModal from "@/components/UsageScriptModal";
import { queryKeys } from "@/lib/query/keys";
import type { Provider, UsageScript } from "@/types";
import { mockInvoke } from "../msw/invokeRecorder";
import { createTestQueryClient } from "../utils/testQueryClient";

// CCS-088 / F3-10: UsageScriptModal's main transitions (enable with
// confirmation, save validation, test script) against real query hooks and
// MSW instead of a mocked API layer.

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

const SCRIPT_WITH_RETURN = `({
  request: { url: "{{baseUrl}}/usage", method: "GET" },
  extractor: function (response) { return { remaining: response.left }; }
})`;

const provider = (usageScript?: Partial<UsageScript>): Provider => ({
  id: "relay",
  name: "Relay",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://relay.example.com/",
      ANTHROPIC_AUTH_TOKEN: "sk-relay",
    },
  },
  meta: usageScript
    ? {
        usage_script: {
          enabled: true,
          language: "javascript",
          code: SCRIPT_WITH_RETURN,
          timeout: 10,
          templateType: "custom",
          ...usageScript,
        } as UsageScript,
      }
    : undefined,
});

function renderModal(p: Provider) {
  const client = createTestQueryClient();
  const onSave = vi.fn();
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <UsageScriptModal
        provider={p}
        appId="claude"
        isOpen
        onClose={onClose}
        onSave={onSave}
      />
    </QueryClientProvider>,
  );
  return { client, onSave, onClose };
}

// jsdom has no layout: CodeMirror measures text ranges on focus and would
// log a TypeError for each render without these stubs.
beforeAll(() => {
  const empty = () => [] as unknown as DOMRectList;
  const rect = () => new DOMRect(0, 0, 0, 0);
  Range.prototype.getClientRects ??= empty;
  Range.prototype.getBoundingClientRect ??= rect;
});

describe("UsageScriptModal", () => {
  beforeEach(() => {
    Object.values(toastMocks).forEach((fn) => fn.mockReset());
  });

  it("saves an enabled script with its template type and closes", () => {
    const { onSave, onClose } = renderModal(provider({}));
    fireEvent.click(screen.getByRole("button", { name: "Save config" }));
    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({
        enabled: true,
        code: SCRIPT_WITH_RETURN,
        templateType: "custom",
      }),
    );
    expect(onClose).toHaveBeenCalled();
  });

  it("refuses to save a script without a return statement", () => {
    const { onSave } = renderModal(provider({ code: "({ request: {} })" }));
    fireEvent.click(screen.getByRole("button", { name: "Save config" }));
    expect(toastMocks.error).toHaveBeenCalledWith(
      "Script must contain return statement",
      { duration: 5000 },
    );
    expect(onSave).not.toHaveBeenCalled();
  });

  it("asks for confirmation before enabling, then records it in settings", async () => {
    const { callsTo } = mockInvoke({
      get_settings: { usageConfirmed: false, language: "en" },
      save_settings: true,
    });
    const { onSave } = renderModal(provider({ enabled: false }));
    await waitFor(() => expect(callsTo("get_settings")).not.toHaveLength(0));

    fireEvent.click(screen.getByRole("switch", { name: "Enable usage query" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "I understand, configure" }),
    );
    await waitFor(() => expect(callsTo("save_settings")).toHaveLength(1));
    expect(callsTo("save_settings")[0].args.settings).toMatchObject({
      usageConfirmed: true,
    });
    await waitFor(() =>
      expect(
        screen.getByRole("switch", { name: "Enable usage query" }),
      ).toBeChecked(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Save config" }));
    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({ enabled: true }),
    );
  });

  it("tests the script and caches a successful result", async () => {
    const result = {
      success: true,
      data: [{ planName: "Pro", remaining: 12, unit: "USD" }],
    };
    const { callsTo } = mockInvoke({ testUsageScript: result });
    const { client } = renderModal(provider({}));
    fireEvent.click(screen.getByRole("button", { name: "Test script" }));
    await waitFor(() => expect(toastMocks.success).toHaveBeenCalledTimes(1));
    expect(String(toastMocks.success.mock.calls[0][0])).toContain(
      "Test successful!",
    );
    expect(callsTo("testUsageScript")[0].args).toMatchObject({
      providerId: "relay",
      app: "claude",
      scriptCode: SCRIPT_WITH_RETURN,
      templateType: "custom",
    });
    expect(
      client.getQueryData(queryKeys.usageScript.byProvider("relay", "claude")),
    ).toEqual(result);
  });

  it("shows the backend error when the test fails", async () => {
    mockInvoke({
      testUsageScript: { success: false, error: "HTTP 401" },
    });
    renderModal(provider({}));
    fireEvent.click(screen.getByRole("button", { name: "Test script" }));
    await waitFor(() => expect(toastMocks.error).toHaveBeenCalledTimes(1));
    expect(toastMocks.error.mock.calls[0][0]).toBe("Test failed: HTTP 401");
  });
});
