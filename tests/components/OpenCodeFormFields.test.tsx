import { fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { OpenCodeFormFields } from "@/components/providers/forms/OpenCodeFormFields";
import { Form } from "@/components/ui/form";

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
  fireEvent.click(
    screen.getByRole("button", { name: "opencode.toggleModelDetails" }),
  );
};

describe("OpenCodeFormFields", () => {
  it("surfaces existing provider headers", () => {
    renderOpenCodeForm({
      headers: {
        "HTTP-Referer": "https://cc-switch.app",
        "opencode.headerNamePlaceholder": "CC Switch",
      },
    });

    expect(screen.getByDisplayValue("HTTP-Referer")).toBeInTheDocument();
    expect(
      screen.getByDisplayValue("https://cc-switch.app"),
    ).toBeInTheDocument();
    expect(
      screen.getByDisplayValue("opencode.headerNamePlaceholder"),
    ).toBeInTheDocument();
    expect(screen.getByDisplayValue("CC Switch")).toBeInTheDocument();
  });

  it("updates provider headers", () => {
    const onHeadersChange = vi.fn();
    renderOpenCodeForm({
      headers: { "opencode.headerNamePlaceholder": "CC Switch" },
      onHeadersChange,
    });

    fireEvent.change(screen.getByDisplayValue("CC Switch"), {
      target: { value: "OpenCode" },
    });

    expect(onHeadersChange).toHaveBeenCalledWith({
      "opencode.headerNamePlaceholder": "OpenCode",
    });
  });

  it("shows a blank header name for newly added headers", () => {
    const onHeadersChange = vi.fn();
    const { rerender, props } = renderOpenCodeForm({ onHeadersChange });

    fireEvent.click(screen.getByRole("button", { name: "opencode.addHeader" }));

    const nextHeaders = onHeadersChange.mock.calls[0][0];
    const headerKey = Object.keys(nextHeaders)[0];
    expect(headerKey).toMatch(/^draft-header:/);

    rerender(
      <FormShell>
        <OpenCodeFormFields {...props} headers={nextHeaders} />
      </FormShell>,
    );

    expect(
      screen.getByPlaceholderText("opencode.headerNamePlaceholder"),
    ).toHaveValue("");
  });

  it("removes provider headers", () => {
    const onHeadersChange = vi.fn();
    renderOpenCodeForm({
      headers: { "opencode.headerNamePlaceholder": "CC Switch" },
      onHeadersChange,
    });

    fireEvent.click(
      screen.getByRole("button", { name: "opencode.removeHeader" }),
    );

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

    expect(screen.getByLabelText("opencode.limitContext")).toHaveValue(1048576);
    expect(screen.getByLabelText("opencode.limitOutput")).toHaveValue(131072);
  });

  it("updates model token limits as structured numbers", () => {
    const onModelsChange = vi.fn();
    renderOpenCodeForm({ onModelsChange });

    expandFirstModel();
    fireEvent.change(screen.getByLabelText("opencode.limitContext"), {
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
    fireEvent.change(screen.getByLabelText("opencode.limitContext"), {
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
    fireEvent.change(screen.getByLabelText("opencode.limitOutput"), {
      target: { value: "" },
    });

    expect(onModelsChange).toHaveBeenLastCalledWith({
      "kimi-k2": {
        name: "Kimi K2",
      },
    });
  });

  // REF-26: model, option and extra-option editing pinned before the split
  // into a state hook and presentational parts.
  describe("model list editing", () => {
    it("adds, renames, relabels and removes models", () => {
      const onModelsChange = vi.fn();
      renderOpenCodeForm({ onModelsChange });

      fireEvent.click(
        screen.getByRole("button", { name: /opencode.addModel/ }),
      );
      const added = onModelsChange.mock.lastCall![0];
      expect(Object.keys(added)).toHaveLength(2);
      expect(Object.entries(added)[1][1]).toEqual({ name: "" });

      const idInput = screen.getByDisplayValue("kimi-k2");
      fireEvent.change(idInput, { target: { value: "kimi-k3" } });
      fireEvent.blur(idInput);
      expect(onModelsChange).toHaveBeenLastCalledWith({
        "kimi-k3": {
          name: "Kimi K2",
          limit: { context: 1048576, output: 131072 },
        },
      });

      fireEvent.change(screen.getByDisplayValue("Kimi K2"), {
        target: { value: "Kimi" },
      });
      expect(onModelsChange.mock.lastCall![0]["kimi-k2"].name).toBe("Kimi");

      fireEvent.click(
        screen.getAllByRole("button", { name: "a11y.delete" })[0],
      );
      expect(onModelsChange).toHaveBeenLastCalledWith({});
    });

    it("edits SDK options with JSON-parsed values", () => {
      const onModelsChange = vi.fn();
      renderOpenCodeForm({
        onModelsChange,
        models: { m: { name: "M", options: { temperature: 0.5 } } },
      });
      expandFirstModel();

      const value = screen.getByDisplayValue("0.5");
      fireEvent.change(value, { target: { value: "0.7" } });
      expect(onModelsChange).toHaveBeenLastCalledWith({
        m: { name: "M", options: { temperature: 0.7 } },
      });
      fireEvent.change(value, { target: { value: "fast" } });
      expect(onModelsChange).toHaveBeenLastCalledWith({
        m: { name: "M", options: { temperature: "fast" } },
      });

      const key = screen.getByDisplayValue("temperature");
      fireEvent.change(key, { target: { value: "top_p" } });
      fireEvent.blur(key);
      expect(onModelsChange).toHaveBeenLastCalledWith({
        m: { name: "M", options: { top_p: 0.5 } },
      });

      const addButtons = screen.getAllByRole("button", { name: "a11y.add" });
      fireEvent.click(addButtons[addButtons.length - 1]);
      expect(Object.keys(onModelsChange.mock.lastCall![0].m.options)).toEqual([
        "temperature",
        expect.stringMatching(/^option-/),
      ]);

      const deletes = screen.getAllByRole("button", { name: "a11y.delete" });
      fireEvent.click(deletes[deletes.length - 1]);
      expect(onModelsChange).toHaveBeenLastCalledWith({
        m: { name: "M", options: undefined },
      });
    });

    it("edits model extra fields and rejects reserved names", () => {
      const onModelsChange = vi.fn();
      renderOpenCodeForm({
        onModelsChange,
        models: { m: { name: "M", cost: 1 } as never },
      });
      expandFirstModel();

      const key = screen.getByDisplayValue("cost");
      fireEvent.change(key, { target: { value: "name" } });
      fireEvent.blur(key);
      expect(onModelsChange).not.toHaveBeenCalled();

      fireEvent.change(key, { target: { value: "pricing" } });
      fireEvent.blur(key);
      expect(onModelsChange).toHaveBeenLastCalledWith({
        m: { name: "M", pricing: 1 },
      });

      fireEvent.change(screen.getByDisplayValue("1"), {
        target: { value: '{"in":2}' },
      });
      expect(onModelsChange).toHaveBeenLastCalledWith({
        m: { name: "M", cost: { in: 2 } },
      });

      fireEvent.click(screen.getAllByRole("button", { name: "a11y.add" })[0]);
      expect(
        Object.keys(onModelsChange.mock.lastCall![0].m).some((k) =>
          k.startsWith("option-"),
        ),
      ).toBe(true);

      const deletes = screen.getAllByRole("button", { name: "a11y.delete" });
      fireEvent.click(deletes[1]);
      expect(onModelsChange).toHaveBeenLastCalledWith({ m: { name: "M" } });
    });
  });

  describe("extra provider options", () => {
    it("adds, renames, edits and removes extra options", () => {
      const onExtraOptionsChange = vi.fn();
      renderOpenCodeForm({
        extraOptions: { timeout: "30" },
        onExtraOptionsChange,
      });

      fireEvent.change(screen.getByDisplayValue("30"), {
        target: { value: "60" },
      });
      expect(onExtraOptionsChange).toHaveBeenLastCalledWith({ timeout: "60" });

      const key = screen.getByDisplayValue("timeout");
      fireEvent.change(key, { target: { value: "retries" } });
      fireEvent.blur(key);
      expect(onExtraOptionsChange).toHaveBeenLastCalledWith({ retries: "30" });

      fireEvent.click(
        screen.getByRole("button", { name: /opencode.addExtraOption/ }),
      );
      expect(Object.keys(onExtraOptionsChange.mock.lastCall![0])).toHaveLength(
        2,
      );

      const deletes = screen.getAllByRole("button", { name: "a11y.delete" });
      fireEvent.click(deletes[0]);
      expect(onExtraOptionsChange).toHaveBeenLastCalledWith({});
    });
  });
});
