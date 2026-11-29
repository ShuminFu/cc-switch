import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useRealZhLocale } from "../utils/realLocale";

useRealZhLocale();

function renderGeminiForm(
  initialData?: ComponentProps<typeof ProviderForm>["initialData"],
) {
  // Skip the one-time "common config" notice dialog.
  setSettings({ commonConfigConfirmed: true });
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId="gemini"
        providerId={initialData ? "gemini-1" : undefined}
        submitLabel="保存"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={initialData}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

describe("ProviderForm (Gemini)", () => {
  it("submits edited env + config as the Gemini settings payload", async () => {
    const { onSubmit } = renderGeminiForm({
      name: "Relay",
      category: "custom",
      settingsConfig: {
        env: {
          GEMINI_API_KEY: "sk-old",
          GOOGLE_GEMINI_BASE_URL: "https://relay.example.com",
          GEMINI_MODEL: "gemini-2.5-pro",
        },
        config: { general: { previewFeatures: true } },
      },
      meta: { commonConfigEnabled: false },
    });

    const apiKeyInput = await screen.findByDisplayValue("sk-old");
    fireEvent.change(apiKeyInput, { target: { value: " sk-new " } });

    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const values = onSubmit.mock.calls[0][0];
    const settings = JSON.parse(values.settingsConfig);
    expect(settings).toEqual({
      env: {
        GEMINI_API_KEY: "sk-new",
        GOOGLE_GEMINI_BASE_URL: "https://relay.example.com",
        GEMINI_MODEL: "gemini-2.5-pro",
      },
      config: { general: { previewFeatures: true } },
    });
    expect(values.meta?.commonConfigEnabled).toBe(false);
    expect(values.name).toBe("Relay");
  });

  it("asks for confirmation when a custom provider has no endpoint or key", async () => {
    const { onSubmit } = renderGeminiForm({
      name: "Empty",
      category: "custom",
      settingsConfig: { env: {}, config: {} },
    });

    fireEvent.click(await screen.findByRole("button", { name: "保存" }));

    expect(
      await screen.findByText(/非官方供应商请填写 API 端点/),
    ).toBeInTheDocument();
    expect(screen.getByText(/非官方供应商请填写 API Key/)).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });
});
