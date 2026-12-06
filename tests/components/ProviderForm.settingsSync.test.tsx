import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useDarkMode } from "@/hooks/useDarkMode";
import {
  byId,
  changeValue,
  clickSubmit,
  failOnUnhandledRequests,
  getSubmittedPayload,
  nameInput,
  renderProviderForm,
} from "./helpers/renderProviderForm";

vi.mock("@/components/JsonEditor", () => import("./helpers/jsonEditorMock"));

// ProviderForm calls useDarkMode exactly once per render, so the mock's call
// count doubles as a render counter.
vi.mock("@/hooks/useDarkMode", () => ({
  useDarkMode: vi.fn(() => false),
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

failOnUnhandledRequests();

const claudeJsonEditor = () =>
  screen.getByPlaceholderText(/"ANTHROPIC_AUTH_TOKEN": "your-api-key-here"/);

const editJson = (config: Record<string, unknown>) =>
  changeValue(claudeJsonEditor(), JSON.stringify(config, null, 2));

const renderClaudeForm = async () => {
  const view = renderProviderForm({ appId: "claude" });
  await view.waitForReady();
  changeValue(nameInput(view.container), "Relay");
  return view;
};

describe("ProviderForm settingsConfig sync (claude)", () => {
  let consoleError: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    consoleError = vi.spyOn(console, "error");
  });

  afterEach(() => {
    const loops = consoleError.mock.calls.filter((args) =>
      String(args[0]).includes("Maximum update depth"),
    );
    consoleError.mockRestore();
    expect(loops).toEqual([]);
  });

  it("API key input keeps keys added in the JSON editor", async () => {
    const { container, user, onSubmit } = await renderClaudeForm();

    editJson({
      env: { FOO: "bar", ANTHROPIC_BASE_URL: "https://json.example.com" },
    });
    changeValue(byId(container, "apiKey"), "sk-typed");
    await clickSubmit(user);

    const { settings } = await getSubmittedPayload(onSubmit);
    expect(settings.env).toEqual({
      FOO: "bar",
      ANTHROPIC_BASE_URL: "https://json.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-typed",
    });
  });

  it("base URL input keeps keys added in the JSON editor", async () => {
    const { container, user, onSubmit } = await renderClaudeForm();

    editJson({ env: { FOO: "bar", ANTHROPIC_AUTH_TOKEN: "sk-json" } });
    changeValue(byId(container, "baseUrl"), "https://typed.example.com");
    await clickSubmit(user);

    const { settings } = await getSubmittedPayload(onSubmit);
    expect(settings.env).toEqual({
      FOO: "bar",
      ANTHROPIC_AUTH_TOKEN: "sk-json",
      ANTHROPIC_BASE_URL: "https://typed.example.com",
    });
  });

  it("model input keeps keys added in the JSON editor", async () => {
    const { container, user, onSubmit } = await renderClaudeForm();
    await user.click(
      screen.getByRole("button", {
        name: /providerForm\.advancedOptionsToggle/,
      }),
    );

    editJson({
      env: {
        FOO: "bar",
        ANTHROPIC_AUTH_TOKEN: "sk-json",
        ANTHROPIC_BASE_URL: "https://json.example.com",
      },
    });
    changeValue(byId(container, "claudeModel"), "relay-model");
    await clickSubmit(user);

    const { settings } = await getSubmittedPayload(onSubmit);
    expect(settings.env).toEqual({
      FOO: "bar",
      ANTHROPIC_AUTH_TOKEN: "sk-json",
      ANTHROPIC_BASE_URL: "https://json.example.com",
      ANTHROPIC_MODEL: "relay-model",
    });
  });

  it("common-config toggle keeps keys added in the JSON editor", async () => {
    const { container, user, onSubmit } = await renderClaudeForm();
    const toggle = byId(container, "useCommonConfig");
    // Add mode applies the (default) common config snippet.
    expect(toggle).toBeChecked();

    editJson({
      env: {
        FOO: "bar",
        ANTHROPIC_AUTH_TOKEN: "sk-json",
        ANTHROPIC_BASE_URL: "https://json.example.com",
      },
      includeCoAuthoredBy: false,
    });
    await user.click(toggle);
    expect(toggle).not.toBeChecked();
    await clickSubmit(user);

    const { payload, settings } = await getSubmittedPayload(onSubmit);
    expect(settings).toEqual({
      env: {
        FOO: "bar",
        ANTHROPIC_AUTH_TOKEN: "sk-json",
        ANTHROPIC_BASE_URL: "https://json.example.com",
      },
    });
    expect(payload.meta?.commonConfigEnabled).toBe(false);
  });

  it("structured inputs reflect values edited in the JSON", async () => {
    const { container } = await renderClaudeForm();

    editJson({
      env: {
        ANTHROPIC_AUTH_TOKEN: "sk-from-json",
        ANTHROPIC_BASE_URL: "https://json.example.com",
      },
    });

    await waitFor(() => {
      expect(byId(container, "apiKey")).toHaveValue("sk-from-json");
      expect(byId(container, "baseUrl")).toHaveValue(
        "https://json.example.com",
      );
    });
  });

  it("keeps the structured inputs while the JSON is half-typed", async () => {
    const { container, user } = await renderClaudeForm();
    await user.click(
      screen.getByRole("button", {
        name: /providerForm\.advancedOptionsToggle/,
      }),
    );

    editJson({
      env: {
        ANTHROPIC_AUTH_TOKEN: "sk-json",
        ANTHROPIC_BASE_URL: "https://json.example.com",
        ANTHROPIC_MODEL: "relay-model",
      },
      includeCoAuthoredBy: false,
    });
    await waitFor(() => {
      expect(byId(container, "claudeModel")).toHaveValue("relay-model");
    });
    expect(byId(container, "useCommonConfig")).toBeChecked();

    // Mid-edit the JSON does not parse; the inputs keep their last values.
    changeValue(claudeJsonEditor(), '{\n  "env": {\n    "ANTHROPIC_MODEL": "');

    expect(byId(container, "claudeModel")).toHaveValue("relay-model");
    expect(byId(container, "apiKey")).toHaveValue("sk-json");
    expect(byId(container, "baseUrl")).toHaveValue("https://json.example.com");
    expect(byId(container, "useCommonConfig")).toBeChecked();
  });

  it("re-renders a bounded number of times per API key keystroke", async () => {
    const { container, user } = await renderClaudeForm();
    const input = byId(container, "apiKey");
    await user.click(input);
    const renders = vi.mocked(useDarkMode);

    renders.mockClear();
    await user.keyboard("s");
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));

    expect(input).toHaveValue("s");
    expect(renders.mock.calls.length).toBeGreaterThan(0);
    expect(renders.mock.calls.length).toBeLessThanOrEqual(5);
  });
});
