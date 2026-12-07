import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";
import { setLiveProviderIds, setProviders, setSettings } from "../msw/state";

const TAURI_ENDPOINT = "http://tauri.local";

const toastErrorMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    error: toastErrorMock,
    success: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

type AdditiveApp = Extract<AppId, "opencode" | "openclaw" | "hermes">;

const KEY_FIELD: Record<
  AdditiveApp,
  { id: string; label: RegExp; required: string; duplicate: string }
> = {
  opencode: {
    id: "opencode-key",
    label: /opencode\.providerKey/,
    required: "opencode.providerKeyRequired",
    duplicate: "opencode.providerKeyDuplicate",
  },
  openclaw: {
    id: "openclaw-key",
    label: /openclaw\.providerKey/,
    required: "openclaw.providerKeyRequired",
    duplicate: "openclaw.providerKeyDuplicate",
  },
  hermes: {
    id: "hermes-key",
    // Hermes passes defaultValues, so the fallback text is rendered
    label: /Provider Key/,
    required: "hermes.form.providerKeyRequired",
    duplicate: "hermes.form.providerKeyDuplicate",
  },
};

function renderAddForm(appId: AdditiveApp) {
  const onSubmit = vi.fn();
  const { container } = render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />
    </QueryClientProvider>,
  );
  return { onSubmit, container };
}

const clickSave = () =>
  fireEvent.click(screen.getByRole("button", { name: "save" }));

describe("ProviderForm provider-key field (additive apps)", () => {
  beforeEach(() => {
    setSettings({ commonConfigConfirmed: true });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_hermes_live_provider_ids`, () =>
        HttpResponse.json([]),
      ),
    );
  });

  it.each(Object.keys(KEY_FIELD) as AdditiveApp[])(
    "%s: renders the shared key field with its DOM id",
    async (appId) => {
      const { container } = renderAddForm(appId);
      const input = (await screen.findByLabelText(
        KEY_FIELD[appId].label,
      )) as HTMLInputElement;
      expect(input.id).toBe(KEY_FIELD[appId].id);
      expect(container.querySelector(`#${KEY_FIELD[appId].id}`)).toBe(input);
    },
  );

  it.each(Object.keys(KEY_FIELD) as AdditiveApp[])(
    "%s: an empty key blocks submit with the app's required message",
    async (appId) => {
      const { onSubmit } = renderAddForm(appId);
      await screen.findByLabelText(KEY_FIELD[appId].label);
      clickSave();
      await waitFor(() =>
        expect(toastErrorMock).toHaveBeenCalledWith(KEY_FIELD[appId].required),
      );
      expect(onSubmit).not.toHaveBeenCalled();
    },
  );

  it.each(Object.keys(KEY_FIELD) as AdditiveApp[])(
    "%s: a duplicate key blocks submit with the app's duplicate message",
    async (appId) => {
      setProviders(appId, {
        taken: {
          id: "taken",
          name: "Taken",
          settingsConfig: {},
        },
      } as any);
      const { onSubmit } = renderAddForm(appId);
      const input = await screen.findByLabelText(KEY_FIELD[appId].label);
      fireEvent.change(input, { target: { value: "Taken" } });
      // Inline duplicate message appears once the existing keys are loaded
      await screen.findByText(KEY_FIELD[appId].duplicate);
      clickSave();
      await waitFor(() =>
        expect(toastErrorMock).toHaveBeenCalledWith(KEY_FIELD[appId].duplicate),
      );
      expect(onSubmit).not.toHaveBeenCalled();
    },
  );

  it("edit mode: a locked key is not treated as a duplicate", async () => {
    setLiveProviderIds("openclaw", ["mine"]);
    setProviders("openclaw", {
      mine: { id: "mine", name: "Mine", settingsConfig: {} },
    } as any);
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="openclaw"
          providerId="mine"
          submitLabel="save"
          onSubmit={vi.fn()}
          onCancel={vi.fn()}
          initialData={{
            name: "Mine",
            settingsConfig: {
              baseUrl: "https://api.example.com/v1",
              apiKey: "sk",
              api: "openai-completions",
              models: [{ id: "m1", name: "m1" }],
            },
          }}
        />
      </QueryClientProvider>,
    );
    const input = (await screen.findByLabelText(
      KEY_FIELD.openclaw.label,
    )) as HTMLInputElement;
    await waitFor(() => expect(input).toBeDisabled());
    expect(input.value).toBe("mine");
    // The locked hint's defaultValue is shown (no translations in tests)
    expect(
      screen.getByText("该供应商已添加到应用配置中，供应商标识不可修改"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText(KEY_FIELD.openclaw.duplicate),
    ).not.toBeInTheDocument();
  });
});
