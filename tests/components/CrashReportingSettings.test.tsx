import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";

const preview = vi.fn();
const send = vi.fn();
const diagnostics = vi.fn();
const mutate = vi.fn();
let settings: Record<string, unknown> = {};

vi.mock("@/lib/api/crashReport", () => ({
  crashReportApi: {
    preview: () => preview(),
    send: (p: string) => send(p),
    diagnostics: () => diagnostics(),
  },
}));
vi.mock("@/lib/query/queries", () => ({
  useSettingsQuery: () => ({ data: settings }),
}));
vi.mock("@/lib/query/mutations", () => ({
  useSaveSettingsMutation: () => ({ mutate, isPending: false }),
}));
vi.mock("@/lib/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

import { CrashReportingSettings } from "@/components/settings/CrashReportingSettings";

const PAYLOAD = '{\n  "schema": "cc-switch-crash/v1",\n  "crashes": []\n}';

describe("SR-04: crash reporting settings", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
    preview.mockResolvedValue({
      payload: PAYLOAD,
      crashCount: 0,
      enabled: false,
      endpoint: null,
    });
  });

  it("is off by default: the payload can be previewed but not sent", async () => {
    settings = {};
    render(<CrashReportingSettings />);
    const toggle = screen.getByRole("switch", {
      name: "Upload crash reports",
    });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    expect(screen.queryByLabelText("Report endpoint")).toBeNull();

    fireEvent.click(screen.getByText("Preview report"));
    expect(
      (await screen.findByTestId("crash-report-payload")).textContent,
    ).toBe(PAYLOAD);
    const sendButton = screen
      .getByText("Send this report")
      .closest("button") as HTMLButtonElement;
    expect(sendButton.disabled).toBe(true);

    fireEvent.click(toggle);
    expect(mutate).toHaveBeenCalledWith(
      expect.objectContaining({ crashReportUpload: true }),
    );
  });

  it("sends exactly the previewed payload once enabled with an endpoint", async () => {
    settings = {
      crashReportUpload: true,
      crashReportEndpoint: "https://crash.example/report",
    };
    send.mockResolvedValue(undefined);
    render(<CrashReportingSettings />);
    fireEvent.click(screen.getByText("Preview report"));
    await screen.findByTestId("crash-report-payload");
    fireEvent.click(screen.getByText("Send this report"));
    await waitFor(() => expect(send).toHaveBeenCalledWith(PAYLOAD));
  });

  it("copies redacted diagnostics to the clipboard", async () => {
    settings = {};
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    diagnostics.mockResolvedValue("### CC Switch diagnostics");
    render(<CrashReportingSettings />);
    fireEvent.click(screen.getByText("Copy diagnostics"));
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("### CC Switch diagnostics"),
    );
  });
});
