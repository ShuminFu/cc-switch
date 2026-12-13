import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 20_000 });

/**
 * CCS-075: preset partner metadata must reach meta for new providers whether
 * or not draft endpoints exist, and editing must keep what is stored.
 */

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      data-testid="json-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

type FormProps = Parameters<typeof ProviderForm>[0];

function renderForm(props: Partial<FormProps> & Pick<FormProps, "appId">) {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        {...props}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

async function selectPreset(name: string | RegExp) {
  fireEvent.click(await screen.findByRole("button", { name }));
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

async function submit(onSubmit: ReturnType<typeof vi.fn>) {
  fireEvent.click(screen.getByRole("button", { name: "save" }));
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  return onSubmit.mock.calls[0][0] as ProviderFormValues;
}

describe("ProviderForm partner metadata (CCS-075)", () => {
  it("stores partnerPromotionKey for Google Official without draft endpoints", async () => {
    const { onSubmit } = renderForm({ appId: "gemini" });
    await selectPreset(/Google Official/);

    const values = await submit(onSubmit);

    expect(values.meta?.partnerPromotionKey).toBe("google-official");
    expect(values.meta?.custom_endpoints).toBeUndefined();
    expect(values).not.toHaveProperty("isPartner");
  });

  it("stores isPartner for a partner preset without draft endpoints", async () => {
    const { onSubmit } = renderForm({ appId: "claude" });
    await selectPreset(/PatewayAI/);
    fireEvent.change(document.getElementById("apiKey")!, {
      target: { value: "sk-test" },
    });

    const values = await submit(onSubmit);

    expect(values.meta?.isPartner).toBe(true);
    expect(values.meta?.custom_endpoints).toBeUndefined();
    expect(values).not.toHaveProperty("isPartner");
  });

  it("keeps stored partner metadata when editing", async () => {
    const { onSubmit } = renderForm({
      appId: "gemini",
      providerId: "gemini-oauth",
      initialData: {
        name: "Gemini OAuth",
        category: "official",
        settingsConfig: { env: {}, config: {} },
        meta: { isPartner: true, partnerPromotionKey: "google-official" },
      },
    });
    await waitFor(() =>
      expect(screen.getAllByTestId("json-editor").length).toBeGreaterThan(0),
    );

    const values = await submit(onSubmit);

    expect(values.meta?.isPartner).toBe(true);
    expect(values.meta?.partnerPromotionKey).toBe("google-official");
  });
});
