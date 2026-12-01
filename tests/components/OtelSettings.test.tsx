import { beforeEach, describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import { OtelSettingsSection } from "@/components/proxy/OtelSettings";
import { mockCommand } from "../utils/mockCommand";

const wrap = (ui: React.ReactElement) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

describe("OB-08 OpenTelemetry export settings", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  it("saves the endpoint and token, and turns export on", async () => {
    mockCommand("get_otel_settings", {
      enabled: false,
      endpoint: "",
      serviceName: "svc",
      hasToken: false,
    });
    const saves = mockCommand("save_otel_settings", ({ update }) => {
      const u = update as Record<string, unknown>;
      return {
        enabled: u.enabled,
        endpoint: u.endpoint,
        serviceName: u.serviceName,
        hasToken: typeof u.token === "string" && u.token !== "",
      };
    });
    wrap(<OtelSettingsSection />);
    const toggle = await screen.findByRole("switch", {
      name: "Export traces",
    });
    expect(toggle).toBeDisabled();
    // The stored settings are loaded before editing.
    await screen.findByDisplayValue("svc");
    fireEvent.change(screen.getByLabelText("Collector endpoint"), {
      target: { value: "http://localhost:4318" },
    });
    fireEvent.change(screen.getByLabelText("Collector token"), {
      target: { value: "tok" },
    });
    fireEvent.click(screen.getByRole("button", { name: /Save/ }));
    await waitFor(() =>
      expect(saves[0]).toEqual({
        update: {
          enabled: false,
          endpoint: "http://localhost:4318",
          serviceName: "svc",
          token: "tok",
        },
      }),
    );
    expect(
      await screen.findByPlaceholderText("Token stored in the system keychain"),
    ).toBeTruthy();
    await waitFor(() => expect(toggle).not.toBeDisabled());
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(saves[1]?.update).toMatchObject({ enabled: true }),
    );
    expect(saves[1].update).not.toHaveProperty("token");
  });
});
