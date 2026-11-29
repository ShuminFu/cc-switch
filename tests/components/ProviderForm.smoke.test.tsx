/**
 * Smoke tests for ProviderForm across apps (CCS-213): every app's form must
 * render its fields and submit through its adapter. Guards the mechanical
 * extraction of ProviderForm into smaller modules.
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";

function renderForm(
  appId: AppId,
  onSubmit = vi.fn(),
  initialData?: Parameters<typeof ProviderForm>[0]["initialData"],
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <TooltipProvider>
        <ProviderForm
          appId={appId}
          submitLabel="save"
          onSubmit={onSubmit}
          onCancel={vi.fn()}
          initialData={initialData}
        />
      </TooltipProvider>
    </QueryClientProvider>,
  );
  return onSubmit;
}

describe("ProviderForm smoke (CCS-213)", () => {
  it.each(["claude", "codex", "gemini", "opencode", "openclaw", "hermes"])(
    "renders the %s form",
    async (appId) => {
      renderForm(appId as AppId);
      expect(
        await screen.findByRole("button", { name: "save" }),
      ).toBeInTheDocument();
      expect(document.getElementById("provider-form")).not.toBeNull();
    },
  );

  it.each([
    ["opencode", "opencode-key"],
    ["openclaw", "openclaw-key"],
    ["hermes", "hermes-key"],
  ])("%s shows the provider key field", async (appId, inputId) => {
    renderForm(appId as AppId);
    await waitFor(() =>
      expect(document.getElementById(inputId)).not.toBeNull(),
    );
    const input = document.getElementById(inputId) as HTMLInputElement;
    fireEvent.change(input, { target: { value: "My Key!" } });
    expect(input.value).toBe("mykey");
  });

  it("submits an edited Codex provider through the adapter", async () => {
    const onSubmit = renderForm("codex", vi.fn(), {
      name: "Edited",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "sk" },
        config:
          'model_provider = "custom"\nmodel = "m"\n\n[model_providers.custom]\nname = "x"\nbase_url = "https://x/v1"\nwire_api = "chat"\n',
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "save" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const payload = onSubmit.mock.calls[0][0];
    const settings = JSON.parse(payload.settingsConfig);
    expect(settings.auth).toEqual({ OPENAI_API_KEY: "sk" });
    expect(settings.config).toContain('wire_api = "responses"');
    expect(payload.name).toBe("Edited");
  });

  it("submits an edited Claude provider with its meta", async () => {
    const onSubmit = renderForm("claude", vi.fn(), {
      name: "Claude custom",
      category: "custom",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://c.example",
          ANTHROPIC_AUTH_TOKEN: "tok",
        },
      },
      meta: { apiFormat: "openai_chat" },
    });
    fireEvent.click(await screen.findByRole("button", { name: "save" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const payload = onSubmit.mock.calls[0][0];
    expect(JSON.parse(payload.settingsConfig).env.ANTHROPIC_BASE_URL).toBe(
      "https://c.example",
    );
    expect(payload.meta.apiFormat).toBe("openai_chat");
  });

  it("applies an OpenClaw preset and re-keys its suggested defaults", async () => {
    const onSubmit = renderForm("openclaw");
    fireEvent.click((await screen.findByText("BytePlus")).closest("button")!);
    await waitFor(() =>
      expect(document.getElementById("openclaw-key")).not.toBeNull(),
    );
    fireEvent.change(document.getElementById("openclaw-key")!, {
      target: { value: "mine" },
    });
    fireEvent.click(screen.getByText("save"));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const payload = onSubmit.mock.calls[0][0];
    expect(payload.providerKey).toBe("mine");
    expect(payload.presetId).toMatch(/^openclaw-/);
    expect(payload.suggestedDefaults.model.primary).toBe(
      "mine/ark-code-latest",
    );
    expect(JSON.parse(payload.settingsConfig).baseUrl).toContain(
      "bytepluses.com",
    );
  });

  it("blocks a Hermes provider without a provider key", async () => {
    const onSubmit = renderForm("hermes");
    fireEvent.click(await screen.findByRole("button", { name: "save" }));
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("submits an edited Gemini provider and clears stale app meta", async () => {
    const onSubmit = renderForm("gemini", vi.fn(), {
      name: "Gemini custom",
      category: "custom",
      settingsConfig: {
        env: {
          GOOGLE_GEMINI_BASE_URL: "https://g.example",
          GEMINI_API_KEY: "key",
          GEMINI_MODEL: "gemini-x",
        },
        config: {},
      },
      meta: { apiFormat: "openai_chat", codexFastMode: true },
    });
    fireEvent.click(await screen.findByRole("button", { name: "save" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const payload = onSubmit.mock.calls[0][0];
    expect(JSON.parse(payload.settingsConfig).env.GEMINI_MODEL).toBe(
      "gemini-x",
    );
    expect(payload.meta.apiFormat).toBeUndefined();
    expect(payload.meta).not.toHaveProperty("codexFastMode");
    expect(payload.meta.commonConfigEnabled).toBe(false);
  });
});
