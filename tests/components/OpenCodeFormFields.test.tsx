import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { OpenCodeFormFields } from "@/components/providers/forms/OpenCodeFormFields";
import { Form } from "@/components/ui/form";

const fetchModelsForConfigMock = vi.hoisted(() => vi.fn());
const toastErrorMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: vi.fn(),
    info: vi.fn(),
  },
}));

vi.mock("@/lib/api/model-fetch", () => ({
  fetchModelsForConfig: (...args: unknown[]) =>
    fetchModelsForConfigMock(...args),
  showFetchModelsError: vi.fn(),
}));

// Render the fetched-model dropdown as plain buttons (Radix menus need a
// pointer environment); disabled ids are exposed as disabled buttons.
vi.mock("@/components/providers/forms/shared", async () => {
  const actual = await vi.importActual<
    typeof import("@/components/providers/forms/shared")
  >("@/components/providers/forms/shared");
  return {
    ...actual,
    ModelDropdown: ({
      models,
      onSelect,
      disabledIds,
    }: {
      models: { id: string }[];
      onSelect: (id: string) => void;
      disabledIds?: readonly string[];
    }) => (
      <div>
        {models.map((m) => (
          <button
            key={m.id}
            type="button"
            data-testid={`fetched-${m.id}`}
            data-disabled={disabledIds?.includes(m.id) ? "true" : "false"}
            onClick={() => onSelect(m.id)}
          >
            {m.id}
          </button>
        ))}
      </div>
    ),
  };
});

type OpenCodeFormFieldsProps = ComponentProps<typeof OpenCodeFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();

  return <Form {...form}>{children}</Form>;
};

const renderOpenCodeForm = (
  overrides: Partial<OpenCodeFormFieldsProps> = {},
) => {
  const props: OpenCodeFormFieldsProps = {
    npm: "@ai-sdk/openai-compatible",
    onNpmChange: vi.fn(),
    apiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "custom",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    baseUrl: "https://api.example.com/v1",
    onBaseUrlChange: vi.fn(),
    headers: {},
    onHeadersChange: vi.fn(),
    models: {
      "kimi-k2": {
        name: "Kimi K2",
        limit: { context: 1048576, output: 131072 },
      },
    },
    onModelsChange: vi.fn(),
    extraOptions: {},
    onExtraOptionsChange: vi.fn(),
    ...overrides,
  };

  return {
    props,
    ...render(
      <FormShell>
        <OpenCodeFormFields {...props} />
      </FormShell>,
    ),
  };
};

const expandFirstModel = () => {
  fireEvent.click(screen.getByRole("button", { name: "Toggle model details" }));
};

describe("OpenCodeFormFields", () => {
  it("surfaces existing provider headers", () => {
    renderOpenCodeForm({
      headers: {
        "HTTP-Referer": "https://cc-switch.app",
        "X-Title": "CC Switch",
      },
    });

    expect(screen.getByDisplayValue("HTTP-Referer")).toBeInTheDocument();
    expect(
      screen.getByDisplayValue("https://cc-switch.app"),
    ).toBeInTheDocument();
    expect(screen.getByDisplayValue("X-Title")).toBeInTheDocument();
    expect(screen.getByDisplayValue("CC Switch")).toBeInTheDocument();
  });

  it("updates provider headers", () => {
    const onHeadersChange = vi.fn();
    renderOpenCodeForm({
      headers: { "X-Title": "CC Switch" },
      onHeadersChange,
    });

    fireEvent.change(screen.getByDisplayValue("CC Switch"), {
      target: { value: "OpenCode" },
    });

    expect(onHeadersChange).toHaveBeenCalledWith({
      "X-Title": "OpenCode",
    });
  });

  it("shows a blank header name for newly added headers", () => {
    const onHeadersChange = vi.fn();
    const { rerender, props } = renderOpenCodeForm({ onHeadersChange });

    fireEvent.click(screen.getByRole("button", { name: "Add header" }));

    const nextHeaders = onHeadersChange.mock.calls[0][0];
    const headerKey = Object.keys(nextHeaders)[0];
    expect(headerKey).toMatch(/^draft-header:/);

    rerender(
      <FormShell>
        <OpenCodeFormFields {...props} headers={nextHeaders} />
      </FormShell>,
    );

    expect(screen.getByPlaceholderText("X-Title")).toHaveValue("");
  });

  it("removes provider headers", () => {
    const onHeadersChange = vi.fn();
    renderOpenCodeForm({
      headers: { "X-Title": "CC Switch" },
      onHeadersChange,
    });

    fireEvent.click(screen.getByRole("button", { name: "Remove header" }));

    expect(onHeadersChange).toHaveBeenCalledWith({});
  });

  it("rejects case-insensitive duplicate header names and restores the input", () => {
    const onHeadersChange = vi.fn();
    renderOpenCodeForm({
      headers: { "X-A": "A", "X-B": "B" },
      onHeadersChange,
    });

    const keyInput = screen.getByDisplayValue("X-B");
    fireEvent.change(keyInput, { target: { value: "x-a" } });
    fireEvent.blur(keyInput);

    expect(onHeadersChange).not.toHaveBeenCalled();
    expect(keyInput).toHaveValue("X-B");
  });

  it("surfaces provider options whose names start with option-", () => {
    renderOpenCodeForm({
      extraOptions: { "option-mode": "legacy" },
    });

    expect(screen.getByDisplayValue("option-mode")).toBeInTheDocument();
    expect(screen.getByDisplayValue("legacy")).toBeInTheDocument();
  });

  it("surfaces existing model token limits", () => {
    renderOpenCodeForm();

    expandFirstModel();

    expect(screen.getByLabelText("Context")).toHaveValue(1048576);
    expect(screen.getByLabelText("Output")).toHaveValue(131072);
  });

  it("updates model token limits as structured numbers", () => {
    const onModelsChange = vi.fn();
    renderOpenCodeForm({ onModelsChange });

    expandFirstModel();
    fireEvent.change(screen.getByLabelText("Context"), {
      target: { value: "2000000" },
    });

    expect(onModelsChange).toHaveBeenCalledWith({
      "kimi-k2": {
        name: "Kimi K2",
        limit: { context: 2000000, output: 131072 },
      },
    });
  });

  it("removes model limit when both fields are cleared", () => {
    const onModelsChange = vi.fn();
    const { rerender, props } = renderOpenCodeForm({ onModelsChange });

    expandFirstModel();
    fireEvent.change(screen.getByLabelText("Context"), {
      target: { value: "" },
    });

    const withoutContext = {
      "kimi-k2": {
        name: "Kimi K2",
        limit: { output: 131072 },
      },
    };
    expect(onModelsChange).toHaveBeenLastCalledWith(withoutContext);

    rerender(
      <FormShell>
        <OpenCodeFormFields {...props} models={withoutContext} />
      </FormShell>,
    );
    fireEvent.change(screen.getByLabelText("Output"), {
      target: { value: "" },
    });

    expect(onModelsChange).toHaveBeenLastCalledWith({
      "kimi-k2": {
        name: "Kimi K2",
      },
    });
  });

  describe("duplicate keys (CCS-172)", () => {
    const twoModels = {
      a: { name: "Model A", options: { x: 1 } },
      b: { name: "Model B" },
    };

    it("rejects renaming a model to an existing ID and keeps both models", () => {
      const onModelsChange = vi.fn();
      renderOpenCodeForm({ models: twoModels, onModelsChange });

      const idInput = screen.getByDisplayValue("a");
      fireEvent.change(idInput, { target: { value: "b" } });
      fireEvent.blur(idInput);

      expect(onModelsChange).not.toHaveBeenCalled();
      expect(idInput).toHaveValue("a");
      expect(toastErrorMock).toHaveBeenCalledWith(
        expect.stringContaining("already exists"),
      );
    });

    it("does not drop a model when an existing ID is picked from fetched models", async () => {
      fetchModelsForConfigMock.mockResolvedValue([
        { id: "a", ownedBy: "x" },
        { id: "b", ownedBy: "x" },
        { id: "c", ownedBy: "x" },
      ]);
      const onModelsChange = vi.fn();
      renderOpenCodeForm({ models: twoModels, onModelsChange });

      fireEvent.click(
        screen.getByRole("button", { name: /providerForm\.fetchModels/ }),
      );
      await waitFor(() =>
        expect(screen.getAllByTestId("fetched-b").length).toBeGreaterThan(0),
      );

      // Existing ids are marked as unavailable in the dropdown...
      expect(screen.getAllByTestId("fetched-b")[0]).toHaveAttribute(
        "data-disabled",
        "true",
      );
      expect(screen.getAllByTestId("fetched-c")[0]).toHaveAttribute(
        "data-disabled",
        "false",
      );
      // ...and selecting one anyway (row "a" -> "b") is rejected.
      fireEvent.click(screen.getAllByTestId("fetched-b")[0]);
      expect(onModelsChange).not.toHaveBeenCalled();

      fireEvent.click(screen.getAllByTestId("fetched-c")[0]);
      const next = onModelsChange.mock.calls[0][0];
      expect(Object.keys(next)).toEqual(["c", "b"]);
    });

    it("rejects the reserved extra option key apiKey", () => {
      const onExtraOptionsChange = vi.fn();
      renderOpenCodeForm({
        extraOptions: { timeout: "30" },
        onExtraOptionsChange,
      });

      const keyInput = screen.getByDisplayValue("timeout");
      fireEvent.change(keyInput, { target: { value: "apiKey" } });
      fireEvent.blur(keyInput);

      expect(onExtraOptionsChange).not.toHaveBeenCalled();
      expect(keyInput).toHaveValue("timeout");
      expect(toastErrorMock).toHaveBeenCalled();
    });

    it("rejects renaming an extra option to an existing key", () => {
      const onExtraOptionsChange = vi.fn();
      renderOpenCodeForm({
        extraOptions: { timeout: "30", retries: "2" },
        onExtraOptionsChange,
      });

      const keyInput = screen.getByDisplayValue("retries");
      fireEvent.change(keyInput, { target: { value: "timeout" } });
      fireEvent.blur(keyInput);

      expect(onExtraOptionsChange).not.toHaveBeenCalled();
      expect(keyInput).toHaveValue("retries");
    });

    it("rejects renaming a per-model option key to an existing key", () => {
      const onModelsChange = vi.fn();
      renderOpenCodeForm({
        models: { a: { name: "Model A", options: { x: 1, y: 2 } } },
        onModelsChange,
      });

      expandFirstModel();
      const keyInput = screen.getByDisplayValue("y");
      fireEvent.change(keyInput, { target: { value: "x" } });
      fireEvent.blur(keyInput);

      expect(onModelsChange).not.toHaveBeenCalled();
      expect(keyInput).toHaveValue("y");
    });
  });
});
