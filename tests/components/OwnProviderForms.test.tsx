/**
 * CCS-614: submission rules of the Claude Desktop and Grok Build forms,
 * pinned before their submit logic moves into form adapters.
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ClaudeDesktopProviderForm } from "@/components/providers/forms/ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "@/components/providers/forms/GrokBuildProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/api/providers", () => ({
  providersApi: {
    getClaudeDesktopDefaultRoutes: () => Promise.resolve([]),
  },
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="raw-config"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

beforeEach(() => {
  toastMock.error.mockReset();
});

function renderDesktop(
  initialData?: ComponentProps<typeof ClaudeDesktopProviderForm>["initialData"],
) {
  const onSubmit = vi.fn();
  const view = render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ClaudeDesktopProviderForm
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={initialData}
      />
    </QueryClientProvider>,
  );
  return { ...view, onSubmit };
}

const desktopSave = () =>
  fireEvent.click(screen.getByRole("button", { name: "save" }));

describe("Claude Desktop submission (CCS-614)", () => {
  it("saves official providers with an empty env and no routing meta", async () => {
    const { onSubmit } = renderDesktop({
      name: " Official ",
      category: "official",
      settingsConfig: { env: { ANTHROPIC_BASE_URL: "x" }, keep: true },
      meta: {
        claudeDesktopMode: "proxy",
        apiFormat: "openai_chat",
        isFullUrl: true,
        claudeDesktopModelRoutes: {},
      },
    });
    expect(
      screen.getByText("claudeDesktop.officialNotice"),
    ).toBeInTheDocument();
    desktopSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const payload = onSubmit.mock.calls[0][0];
    expect(payload.name).toBe("Official");
    expect(JSON.parse(payload.settingsConfig)).toEqual({
      env: {},
      keep: true,
    });
    expect(payload.meta).toEqual({});
    expect(payload.presetCategory).toBe("official");
  });

  it("requires an endpoint and an API key", async () => {
    const { onSubmit } = renderDesktop({ name: "Relay" });
    desktopSave();
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "providerForm.fetchModelsNeedEndpoint",
      ),
    );

    fireEvent.change(screen.getByLabelText("providerForm.apiEndpoint"), {
      target: { value: "https://relay.example.com" },
    });
    desktopSave();
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "providerForm.fetchModelsNeedApiKey",
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("writes the endpoint, key field and direct-mode meta", async () => {
    const { onSubmit } = renderDesktop({
      name: "Relay",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com///",
          ANTHROPIC_API_KEY: "sk-old",
          OTHER: "1",
        },
      },
      meta: { isFullUrl: true, endpointAutoSelect: true },
    });
    desktopSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const payload = onSubmit.mock.calls[0][0];
    expect(JSON.parse(payload.settingsConfig)).toEqual({
      env: {
        OTHER: "1",
        ANTHROPIC_BASE_URL: "https://relay.example.com",
        ANTHROPIC_API_KEY: "sk-old",
      },
    });
    expect(payload.meta).toEqual({
      claudeDesktopMode: "direct",
      apiFormat: "anthropic",
      claudeDesktopModelRoutes: {},
      providerType: undefined,
      authBinding: undefined,
      codexFastMode: undefined,
    });
  });

  it("rejects direct-mode models that are not Claude-safe", async () => {
    const { onSubmit } = renderDesktop({
      name: "Relay",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk",
        },
      },
      meta: {
        claudeDesktopMode: "direct",
        claudeDesktopModelRoutes: {
          "claude-sonnet-4-6": { model: "claude-sonnet-4-6" },
        },
      },
    });
    fireEvent.change(screen.getByDisplayValue("claude-sonnet-4-6"), {
      target: { value: "gpt-5" },
    });
    desktopSave();
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "claudeDesktop.directModelInvalid",
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("requires at least one upstream model in proxy mode", async () => {
    const { onSubmit } = renderDesktop({
      name: "Relay",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://relay.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk",
        },
      },
      meta: {
        claudeDesktopMode: "proxy",
        claudeDesktopModelRoutes: {
          "claude-sonnet-x": { model: "" },
        },
      },
    });
    desktopSave();
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "claudeDesktop.routesRequired",
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("binds the managed account of an OAuth preset", async () => {
    const user = userEvent.setup();
    const { onSubmit } = renderDesktop();
    await user.click(screen.getByRole("button", { name: /Copilot/ }));
    desktopSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const payload = onSubmit.mock.calls[0][0];
    expect(payload.meta.providerType).toBe("github_copilot");
    expect(payload.meta.authBinding).toEqual({
      source: "managed_account",
      authProvider: "github_copilot",
      accountId: undefined,
    });
    expect(payload.presetId).toMatch(/^claude-desktop-/);
    expect(JSON.parse(payload.settingsConfig).env).not.toHaveProperty(
      "ANTHROPIC_AUTH_TOKEN",
    );
  });
});

describe("Grok Build submission (CCS-614)", () => {
  it("blocks saving without the required fields", async () => {
    const onSubmit = vi.fn();
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );
    fireEvent.change(
      document.querySelector<HTMLInputElement>('input[name="name"]')!,
      { target: { value: "Relay" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "providerForm.requiredFields",
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });
});
