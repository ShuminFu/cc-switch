import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 20_000 });

const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastError(...args),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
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

const editors = () => screen.getAllByTestId("json-editor");

const codexEditData = (category: "official" | "custom" = "official") => ({
  name: "Codex",
  category,
  settingsConfig: {
    auth: { OPENAI_API_KEY: "sk-1" },
    config: 'model = "gpt-5"\n',
  },
});

const clickSave = () =>
  fireEvent.click(screen.getByRole("button", { name: "save" }));

const lastToast = () => String(toastError.mock.calls.at(-1)?.[0] ?? "");

describe("ProviderForm editor validation (CCS-067)", () => {
  beforeEach(() => {
    toastError.mockReset();
  });

  it("blocks Codex save when auth.json is unparseable and names auth.json", async () => {
    const { onSubmit } = renderForm({
      appId: "codex",
      initialData: codexEditData(),
    });
    await waitFor(() => expect(editors().length).toBe(2));
    const [auth, config] = editors();
    fireEvent.change(config, { target: { value: 'model = "gpt-5.5"\n' } });
    fireEvent.change(auth, { target: { value: '{ "OPENAI_API_KEY": ' } });

    clickSave();

    await waitFor(() => expect(toastError).toHaveBeenCalled());
    expect(lastToast()).toContain("auth.json");
    expect(lastToast()).toContain("Invalid JSON");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("blocks Codex save when auth.json is not an object", async () => {
    const { onSubmit } = renderForm({
      appId: "codex",
      initialData: codexEditData(),
    });
    await waitFor(() => expect(editors().length).toBe(2));
    fireEvent.change(editors()[0], { target: { value: "[1, 2]" } });

    clickSave();

    await waitFor(() => expect(toastError).toHaveBeenCalled());
    expect(lastToast()).toContain("auth.json");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("blocks Codex save when config.toml is invalid", async () => {
    const { onSubmit } = renderForm({
      appId: "codex",
      initialData: codexEditData(),
    });
    await waitFor(() => expect(editors().length).toBe(2));
    fireEvent.change(editors()[1], { target: { value: "model = = broken" } });

    clickSave();

    await waitFor(() => expect(toastError).toHaveBeenCalled());
    expect(lastToast()).toContain("config.toml");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("treats empty auth.json as {} in both the validator and submit", async () => {
    const { onSubmit } = renderForm({
      appId: "codex",
      initialData: codexEditData(),
    });
    await waitFor(() => expect(editors().length).toBe(2));
    const [auth, config] = editors();
    fireEvent.change(auth, { target: { value: "" } });
    fireEvent.change(config, { target: { value: 'model = "gpt-5.5"\n' } });

    // validator: no error shown for empty auth.json
    expect(screen.queryByText("Invalid JSON format")).not.toBeInTheDocument();

    clickSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(toastError).not.toHaveBeenCalled();
    const saved = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
    expect(saved.auth).toEqual({});
    // the edit is persisted, not the stale initial config
    expect(saved.config).toContain('model = "gpt-5.5"');
  });

  it("blocks Gemini save when the config JSON is invalid", async () => {
    const { onSubmit } = renderForm({
      appId: "gemini",
      initialData: {
        name: "Gemini",
        category: "official",
        settingsConfig: { env: {}, config: { timeout: 1 } },
      },
    });
    await waitFor(() => expect(editors().length).toBe(2));
    fireEvent.change(editors()[1], { target: { value: "{ timeout: " } });

    clickSave();

    await waitFor(() => expect(toastError).toHaveBeenCalled());
    expect(lastToast()).toContain("config.json");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("saves Gemini env and config edits when both are valid", async () => {
    const { onSubmit } = renderForm({
      appId: "gemini",
      initialData: {
        name: "Gemini",
        category: "official",
        settingsConfig: { env: {}, config: { timeout: 1 } },
      },
    });
    await waitFor(() => expect(editors().length).toBe(2));
    fireEvent.change(editors()[0], { target: { value: "FOO=bar" } });
    fireEvent.change(editors()[1], { target: { value: '{"timeout": 2}' } });

    clickSave();

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(JSON.parse(onSubmit.mock.calls[0][0].settingsConfig)).toEqual({
      env: { FOO: "bar" },
      config: { timeout: 2 },
    });
  });
});
