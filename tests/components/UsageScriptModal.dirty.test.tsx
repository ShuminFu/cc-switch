import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import UsageScriptModal from "@/components/UsageScriptModal";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import type { Provider, UsageScript } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => ({ data: { usageConfirmed: true } }),
}));

vi.mock("@/lib/api", () => ({
  usageApi: { testScript: vi.fn() },
  settingsApi: { save: vi.fn(), openExternal: vi.fn() },
}));

vi.mock("@/lib/api/copilot", () => ({
  copilotGetUsage: vi.fn(),
  copilotGetUsageForAccount: vi.fn(),
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    id,
    value,
    onChange,
  }: {
    id?: string;
    value: string;
    onChange?: (value: string) => void;
  }) => (
    <textarea
      aria-label={id}
      value={value}
      onChange={(event) => onChange?.(event.target.value)}
    />
  ),
}));

const discardTitle = "common.unsavedChangesTitle";
const SAVED_CODE = `({
  request: { url: "{{baseUrl}}/balance", method: "GET", headers: {} },
  extractor: function (response) {
    return { remaining: response.balance, unit: "USD" };
  }
})`;

const savedProvider: Provider = {
  id: "relay",
  name: "Relay",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://relay.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-test",
    },
  },
  meta: {
    usage_script: {
      enabled: true,
      language: "javascript",
      code: SAVED_CODE,
      timeout: 10,
      templateType: "custom",
    },
  },
};

/**
 * Reproduces App.tsx: the modal stays mounted after closing (last valid
 * provider) and is re-keyed with an open sequence on every open.
 */
function Harness() {
  const [provider, setProvider] = useState<Provider>(savedProvider);
  const [usageProvider, setUsageProvider] = useState<Provider | null>(null);
  const [usageOpenSeq, setUsageOpenSeq] = useState(0);
  const effectiveUsageProvider = useLastValidValue(usageProvider);

  return (
    <>
      <button
        type="button"
        onClick={() => {
          setUsageOpenSeq((seq) => seq + 1);
          setUsageProvider(provider);
        }}
      >
        open-usage
      </button>
      {effectiveUsageProvider && (
        <UsageScriptModal
          key={`${effectiveUsageProvider.id}:${usageOpenSeq}`}
          provider={effectiveUsageProvider}
          appId="claude"
          isOpen={Boolean(usageProvider)}
          onClose={() => setUsageProvider(null)}
          onSave={(script: UsageScript) =>
            setProvider((prev) => ({
              ...prev,
              meta: { ...prev.meta, usage_script: script },
            }))
          }
        />
      )}
    </>
  );
}

const renderHarness = () =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <Harness />
    </QueryClientProvider>,
  );

const openEditor = async () => {
  fireEvent.click(screen.getByRole("button", { name: "open-usage" }));
  return (await screen.findByRole("textbox", {
    name: "usage-code",
  })) as HTMLTextAreaElement;
};

const panelIsClosed = () =>
  waitFor(() =>
    expect(
      screen.queryByRole("textbox", { name: "usage-code" }),
    ).not.toBeInTheDocument(),
  );

// Each case opens and closes the full usage editor (with exit animations)
// up to three times; allow for a loaded machine.
describe("UsageScriptModal unsaved changes", { timeout: 20_000 }, () => {
  it("closes an untouched editor without asking", async () => {
    renderHarness();
    await openEditor();

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    await panelIsClosed();
    expect(
      screen.queryByRole("dialog", { name: discardTitle }),
    ).not.toBeInTheDocument();
  });

  it("asks before discarding a changed script", async () => {
    renderHarness();
    const editor = await openEditor();

    fireEvent.change(editor, { target: { value: "// edited" } });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));

    expect(
      await screen.findByRole("dialog", { name: discardTitle }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: discardTitle }),
      ).not.toBeInTheDocument(),
    );
    expect(
      (
        screen.getByRole("textbox", {
          name: "usage-code",
        }) as HTMLTextAreaElement
      ).value,
    ).toBe("// edited");

    // 改回原值后不再视为未保存
    fireEvent.change(screen.getByRole("textbox", { name: "usage-code" }), {
      target: { value: SAVED_CODE },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    await panelIsClosed();
  });

  it("discard then reopen shows the saved script", async () => {
    renderHarness();
    const editor = await openEditor();

    fireEvent.change(editor, { target: { value: "// discarded edit" } });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "common.discardChanges" }),
    );
    await panelIsClosed();

    const reopened = await openEditor();
    expect(reopened.value).toBe(SAVED_CODE);

    // 未修改：直接关闭
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    await panelIsClosed();
  });

  it("Mod+S saves, and reopening after a save is not dirty", async () => {
    renderHarness();
    const editor = await openEditor();

    const nextCode = SAVED_CODE.replace("/balance", "/v2/balance");
    fireEvent.change(editor, { target: { value: nextCode } });
    fireEvent.keyDown(editor, { key: "s", ctrlKey: true });
    await panelIsClosed();

    const reopened = await openEditor();
    expect(reopened.value).toBe(nextCode);

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    await panelIsClosed();
    expect(
      screen.queryByRole("dialog", { name: discardTitle }),
    ).not.toBeInTheDocument();
  });
});
