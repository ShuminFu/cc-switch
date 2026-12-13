import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 20_000 });

/**
 * CCS-069: Claude structured-field handlers must read the latest editor text,
 * not a render-time snapshot, so raw JSON edits are never overwritten.
 */

const extractCommonConfigSnippet = vi.fn();

vi.mock("@/lib/api/config", () => ({
  getCommonConfigSnippet: vi.fn(
    async () => '{\n  "includeCoAuthoredBy": false\n}',
  ),
  setCommonConfigSnippet: vi.fn(async () => undefined),
  extractCommonConfigSnippet: (...args: unknown[]) =>
    extractCommonConfigSnippet(...args),
  updateTomlCommonConfigSnippet: vi.fn(async (c: string) => c),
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

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
    footer,
  }: {
    isOpen: boolean;
    children: ReactNode;
    footer?: ReactNode;
  }) =>
    isOpen ? (
      <div data-testid="full-screen-panel">
        {children}
        {footer}
      </div>
    ) : null,
}));

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

const EDIT_DATA = {
  name: "Provider",
  category: "custom" as const,
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://a.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-1",
      ANTHROPIC_MODEL: "m1",
    },
  },
};

function renderForm(initialData: typeof EDIT_DATA | null = EDIT_DATA) {
  const onSubmit = vi.fn();
  const view = render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId="claude"
        submitLabel="save"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={initialData ?? undefined}
      />
    </QueryClientProvider>,
  );
  return { ...view, onSubmit };
}

/** The main settings editor is the JsonEditor whose text holds `env`. */
const mainEditor = () =>
  screen
    .getAllByTestId("json-editor")
    .find((el) =>
      (el as HTMLTextAreaElement).value.includes('"env"'),
    ) as HTMLTextAreaElement;

/** Simulate a raw edit in the JSON editor: add a top-level key. */
function addRawTopLevelKey() {
  const editor = mainEditor();
  const config = JSON.parse(editor.value);
  config.permissions = { allow: ["Bash"] };
  fireEvent.change(editor, {
    target: { value: JSON.stringify(config, null, 2) },
  });
}

async function submitAndGetConfig(onSubmit: ReturnType<typeof vi.fn>) {
  fireEvent.click(screen.getByRole("button", { name: "save" }));
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  return JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
}

async function waitForEditor() {
  await waitFor(() => expect(mainEditor()).toBeTruthy());
  // Let async loads (common config snippet, queries) settle so the raw edit
  // below is not followed by an incidental root re-render.
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
}

describe("ProviderForm Claude raw JSON edits (CCS-069)", () => {
  beforeEach(() => {
    extractCommonConfigSnippet.mockReset();
  });

  it("keeps a raw top-level key when the API key is typed afterwards", async () => {
    const { onSubmit } = renderForm();
    await waitForEditor();
    addRawTopLevelKey();

    fireEvent.change(document.getElementById("apiKey")!, {
      target: { value: "sk-2" },
    });

    const saved = await submitAndGetConfig(onSubmit);
    expect(saved.permissions).toEqual({ allow: ["Bash"] });
    expect(saved.env.ANTHROPIC_AUTH_TOKEN).toBe("sk-2");
  });

  it("keeps a raw env edit when the base URL is typed afterwards", async () => {
    const { onSubmit } = renderForm();
    await waitForEditor();
    const editor = mainEditor();
    const config = JSON.parse(editor.value);
    config.env.MY_FLAG = "1";
    fireEvent.change(editor, {
      target: { value: JSON.stringify(config, null, 2) },
    });

    fireEvent.change(document.getElementById("baseUrl")!, {
      target: { value: "https://b.example.com" },
    });

    const saved = await submitAndGetConfig(onSubmit);
    expect(saved.env.MY_FLAG).toBe("1");
    expect(saved.env.ANTHROPIC_BASE_URL).toBe("https://b.example.com");
  });

  it("keeps a raw top-level key when model fields are edited afterwards", async () => {
    const { onSubmit } = renderForm();
    await waitForEditor();
    addRawTopLevelKey();

    fireEvent.change(document.getElementById("claudeModel")!, {
      target: { value: "m2" },
    });
    fireEvent.change(document.getElementById("claudeDefaultSonnetModel")!, {
      target: { value: "s2" },
    });

    const saved = await submitAndGetConfig(onSubmit);
    expect(saved.permissions).toEqual({ allow: ["Bash"] });
    expect(saved.env.ANTHROPIC_MODEL).toBe("m2");
    expect(saved.env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe("s2");
  });

  it("keeps a raw top-level key when the common config is toggled", async () => {
    const { onSubmit } = renderForm();
    await waitForEditor();
    addRawTopLevelKey();

    const toggle = document.getElementById(
      "useCommonConfig",
    ) as HTMLInputElement;
    fireEvent.click(toggle);
    await waitFor(() => expect(toggle).toBeChecked());

    const saved = await submitAndGetConfig(onSubmit);
    expect(saved.permissions).toEqual({ allow: ["Bash"] });
    expect(saved.includeCoAuthoredBy).toBe(false);
  });

  it("Extract reads the edited editor text", async () => {
    extractCommonConfigSnippet.mockResolvedValue("{}");
    renderForm();
    await waitForEditor();
    addRawTopLevelKey();

    fireEvent.click(screen.getByRole("button", { name: /编辑通用配置/ }));
    fireEvent.click(
      await screen.findByRole("button", { name: /从编辑内容提取/ }),
    );

    await waitFor(() => expect(extractCommonConfigSnippet).toHaveBeenCalled());
    const [, options] = extractCommonConfigSnippet.mock.calls[0] as [
      string,
      { settingsConfig: string },
    ];
    expect(JSON.parse(options.settingsConfig).permissions).toEqual({
      allow: ["Bash"],
    });
  });

  describe("template values", () => {
    async function selectTemplatePreset() {
      const view = renderForm(null);
      fireEvent.click(await screen.findByRole("button", { name: /KAT-Coder/ }));
      await waitFor(() =>
        expect(document.getElementById("template-ENDPOINT_ID")).toBeTruthy(),
      );
      await waitFor(() =>
        expect(mainEditor().value).toContain("KAT-Coder-Pro V1"),
      );
      return view;
    }

    it("keeps a raw top-level key when a template value is typed", async () => {
      await selectTemplatePreset();
      addRawTopLevelKey();

      fireEvent.change(document.getElementById("template-ENDPOINT_ID")!, {
        target: { value: "ep-123" },
      });

      const config = JSON.parse(mainEditor().value);
      expect(config.permissions).toEqual({ allow: ["Bash"] });
      expect(config.env.ANTHROPIC_BASE_URL).toContain("/endpoints/ep-123/");
    });

    it("leaves invalid editor JSON unchanged and shows an error", async () => {
      await selectTemplatePreset();
      const editor = mainEditor();
      const broken = editor.value.replace(/}\s*$/, "");
      fireEvent.change(editor, { target: { value: broken } });

      fireEvent.change(document.getElementById("template-ENDPOINT_ID")!, {
        target: { value: "ep-123" },
      });

      const textareas = screen.getAllByTestId(
        "json-editor",
      ) as HTMLTextAreaElement[];
      expect(textareas.some((el) => el.value === broken)).toBe(true);
      expect(screen.getByRole("alert")).toHaveTextContent(
        /config JSON is invalid/,
      );
    });
  });
});
