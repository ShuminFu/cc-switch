import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { findJsonErrorOffset, formatJsonError } from "@/lib/schemas/provider";
import en from "@/i18n/locales/en.json";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-077: provider-form validation messages follow the UI language.
 */

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 20_000 });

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

const CJK_RE = /[㐀-鿿豈-﫿]/;

function renderClaudeForm() {
  const onSubmit = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId="claude"
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={{
          name: "Provider",
          category: "custom",
          settingsConfig: {
            env: {
              ANTHROPIC_BASE_URL: "https://a.example.com",
              ANTHROPIC_AUTH_TOKEN: "sk-1",
            },
          },
        }}
      />
    </QueryClientProvider>,
  );
  return { onSubmit };
}

describe("ProviderForm validation messages in English (CCS-077)", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  it("shows an English message for website URL 'example.com'", async () => {
    const { onSubmit } = renderClaudeForm();
    fireEvent.change(document.querySelector('input[name="websiteUrl"]')!, {
      target: { value: "example.com" },
    });
    fireEvent.click(screen.getByRole("button", { name: "save" }));

    expect(
      await screen.findByText("Please enter a valid URL"),
    ).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("shows an English invalid-JSON message with a location for the Claude config", async () => {
    const { onSubmit } = renderClaudeForm();
    const editor = await waitFor(
      () =>
        screen
          .getAllByTestId("json-editor")
          .find((el) =>
            (el as HTMLTextAreaElement).value.includes('"env"'),
          ) as HTMLTextAreaElement,
    );
    fireEvent.change(editor, { target: { value: '{ "env": }' } });
    fireEvent.click(screen.getByRole("button", { name: "save" }));

    const message = await screen.findByText(/^JSON format error/);
    expect(message.textContent).not.toMatch(CJK_RE);
    expect(message.textContent).toMatch(/line 1, column 10/);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("formatJsonError keeps line/column and position details", () => {
    const t = (key: string, options?: Record<string, unknown>) =>
      `${key}:${JSON.stringify(options)}`;
    expect(
      formatJsonError(
        new SyntaxError("Unexpected token } in JSON at position 12"),
        t,
      ),
    ).toContain('"position":12');
    expect(
      formatJsonError(
        new SyntaxError(
          "JSON.parse: unexpected character at line 3 column 7 of the JSON data",
        ),
        t,
      ),
    ).toContain('"line":"3","column":"7"');
  });

  it("findJsonErrorOffset locates the first syntax error", () => {
    expect(findJsonErrorOffset('{"a": [1, 2], "b": "x\\n"}')).toBe(-1);
    expect(findJsonErrorOffset('{ "env": }')).toBe(9);
    expect(findJsonErrorOffset('{\n  "a": 1,\n}')).toBe(12);
    expect(findJsonErrorOffset('{"a": tru}')).toBe(6);
    expect(findJsonErrorOffset("{} x")).toBe(3);
    expect(findJsonErrorOffset('{"a": 1')).toBe(7);
  });
});
