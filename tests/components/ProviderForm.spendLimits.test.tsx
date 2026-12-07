import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type { ProviderMeta } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";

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

vi.mock("@/components/providers/forms/GeminiConfigEditor", () => ({
  default: () => <div data-testid="gemini-editor" />,
}));

const INVALID_TOAST = "Spend limits must be positive numbers (USD).";

function renderForm(meta: ProviderMeta = { commonConfigEnabled: false }) {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId="gemini"
        providerId="relay"
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={{
          name: "Relay",
          websiteUrl: "https://relay.example.com",
          category: "third_party",
          settingsConfig: {
            env: {
              GEMINI_API_KEY: "k",
              GOOGLE_GEMINI_BASE_URL: "https://g.example.com",
            },
            config: {},
          },
          meta,
        }}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

const dailyInput = () =>
  screen.getByLabelText("Daily limit (USD)") as HTMLInputElement;
const monthlyInput = () =>
  screen.getByLabelText("Monthly limit (USD)") as HTMLInputElement;
const clickSave = () =>
  fireEvent.click(screen.getByRole("button", { name: "save" }));

describe("ProviderForm spend limits", () => {
  beforeEach(() => {
    setSettings({ commonConfigConfirmed: true });
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_common_config_snippet`, () =>
        HttpResponse.json(null),
      ),
    );
  });

  it("saves daily and monthly limits into meta", async () => {
    const { onSubmit } = renderForm();

    fireEvent.change(dailyInput(), { target: { value: " 5 " } });
    fireEvent.change(monthlyInput(), { target: { value: "100" } });
    clickSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const meta = onSubmit.mock.calls[0][0].meta;
    expect(meta.limitDailyUsd).toBe("5");
    expect(meta.limitMonthlyUsd).toBe("100");
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("shows stored limits when reopened and removes a cleared limit", async () => {
    const { onSubmit } = renderForm({
      commonConfigEnabled: false,
      limitDailyUsd: "5",
      limitMonthlyUsd: "100",
    });

    expect(dailyInput().value).toBe("5");
    expect(monthlyInput().value).toBe("100");

    fireEvent.change(dailyInput(), { target: { value: "" } });
    clickSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const meta = onSubmit.mock.calls[0][0].meta;
    // Written as undefined so the old value spread from baseMeta is removed.
    expect("limitDailyUsd" in meta).toBe(true);
    expect(meta.limitDailyUsd).toBeUndefined();
    expect(JSON.parse(JSON.stringify(meta))).not.toHaveProperty(
      "limitDailyUsd",
    );
    expect(meta.limitMonthlyUsd).toBe("100");
  });

  it.each(["0", "-1", "abc", "NaN", "inf"])(
    "rejects %s with a localized error and does not save",
    async (value) => {
      const { onSubmit } = renderForm();

      fireEvent.change(dailyInput(), { target: { value } });
      clickSave();

      await waitFor(() =>
        expect(toastErrorMock).toHaveBeenCalledWith(INVALID_TOAST),
      );
      expect(onSubmit).not.toHaveBeenCalled();
    },
  );

  it("validates the monthly limit too", async () => {
    const { onSubmit } = renderForm();

    fireEvent.change(monthlyInput(), { target: { value: "0" } });
    clickSave();

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(INVALID_TOAST),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("shows the informational scope hint", () => {
    renderForm();
    expect(
      screen.getByText(
        /counts requests routed through the local proxy on this device/,
      ),
    ).toBeInTheDocument();
  });
});
