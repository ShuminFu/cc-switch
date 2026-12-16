import type { ReactNode } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import { normalizeApiKeyPool } from "@/components/providers/forms/shell/buildProviderPayload";
import { mockInvoke } from "../msw/invokeRecorder";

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

vi.mock("sonner", () => ({
  toast: {
    error: vi.fn(),
    success: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

vi.setConfig({ testTimeout: 30000 });

function renderWithClient(node: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{node}</QueryClientProvider>,
  );
}

const renderForm = (onSubmit: (values: ProviderFormValues) => void) => {
  // No common-config first-run notice over the form.
  mockInvoke({ get_settings: { commonConfigConfirmed: true } });
  return renderWithClient(
    <ProviderForm
      appId="claude"
      providerId="relay-1"
      submitLabel="save"
      onSubmit={onSubmit}
      onCancel={() => {}}
      initialData={{
        name: "Relay",
        category: "custom",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-primary",
          },
        },
        meta: {
          apiKeyPool: [
            { label: "a", key: "sk-a" },
            { label: "b", key: "sk-b" },
          ],
        },
      }}
    />,
  );
};

describe("API key pool editor (CCS-097)", () => {
  it("adds, removes and reorders pool keys and saves them in order", async () => {
    const onSubmit = vi.fn<(values: ProviderFormValues) => void>();
    renderForm(onSubmit);

    expect(await screen.findByLabelText("API key 1")).toHaveValue("sk-a");
    expect(screen.getByLabelText("API key 2")).toHaveValue("sk-b");
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });

    fireEvent.click(screen.getByRole("button", { name: "Move key 2 up" }));
    expect(screen.getByLabelText("API key 1")).toHaveValue("sk-b");

    fireEvent.click(screen.getByRole("button", { name: "Add key" }));
    fireEvent.change(screen.getByLabelText("API key 3"), {
      target: { value: "  sk-c  " },
    });
    fireEvent.change(screen.getByLabelText("Label 3"), {
      target: { value: "c" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Remove key 2" }));

    fireEvent.submit(document.getElementById("provider-form")!);
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0][0].meta?.apiKeyPool).toEqual([
      { label: "b", key: "sk-b" },
      { label: "c", key: "sk-c" },
    ]);
  });

  it("drops the pool when every key is removed", async () => {
    const onSubmit = vi.fn<(values: ProviderFormValues) => void>();
    renderForm(onSubmit);

    await screen.findByLabelText("API key 1");
    fireEvent.click(screen.getByRole("button", { name: "Remove key 2" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove key 1" }));

    fireEvent.submit(document.getElementById("provider-form")!);
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0][0].meta).not.toHaveProperty("apiKeyPool");
  });

  it("normalizes entries: trims, drops blank keys, omits an empty pool", () => {
    expect(
      normalizeApiKeyPool([
        { label: " x ", key: " k1 " },
        { key: "   " },
        { key: "k2" },
      ]),
    ).toEqual([
      { label: "x", key: "k1" },
      { label: "", key: "k2" },
    ]);
    expect(normalizeApiKeyPool([{ key: "" }])).toBeUndefined();
  });
});
