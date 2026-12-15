import {
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import McpFormModal from "@/components/mcp/McpFormModal";
import { useMcpValidation } from "@/components/mcp/useMcpValidation";
import { TomlMcpError, type TomlMcpErrorCode } from "@/utils/tomlUtils";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";

/**
 * CCS-242: MCP TOML errors follow the UI language instead of showing the
 * Chinese text tomlUtils used to throw.
 */

const toastErrorMock = vi.hoisted(() => vi.fn());
const upsertMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: vi.fn(),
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
      data-testid="config-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

vi.mock("@/hooks/useMcp", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/hooks/useMcp")>()),
  useUpsertMcpServer: () => ({ mutateAsync: upsertMock }),
}));

const CJK_RE = /[぀-ヿ㐀-鿿豈-﫿＀-￯]/;

describe("MCP TOML errors follow the UI language (CCS-242)", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    i18n.addResourceBundle("ja", "translation", ja, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  it("shows English errors in the TOML editor and blocks saving", async () => {
    render(
      <McpFormModal onSave={vi.fn()} onClose={vi.fn()} defaultFormat="toml" />,
    );
    const editor = screen.getByTestId("config-editor");

    const expectError = async (toml: string, message: string) => {
      fireEvent.change(editor, { target: { value: toml } });
      const node = await screen.findByText(message);
      expect(node.textContent).not.toMatch(CJK_RE);
    };

    await expectError(
      '[mcp_servers.demo]\ntype = "stdio"\n',
      "MCP servers of type stdio must include a command field",
    );
    await expectError(
      '[mcp_servers.demo]\ntype = "http"\n',
      "MCP servers of type http must include a url field",
    );
    await expectError('type = "ws"\n', "Unsupported MCP server type: ws");
    await expectError(
      '[mcp_servers]\ndemo = "x"\n',
      "The server config must be a TOML table",
    );
    await expectError(
      "foo = 1\n",
      "Unrecognized TOML format. Enter a single MCP server config or use the [mcp_servers.<id>] format",
    );

    fireEvent.change(
      screen.getByPlaceholderText(en.mcp.form.titlePlaceholder),
      {
        target: { value: "demo" },
      },
    );
    fireEvent.click(screen.getByRole("button", { name: en.common.add }));

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(en.mcp.error.tomlInvalid, {
        duration: 3000,
      }),
    );
    expect(
      screen.getByText(
        "Unrecognized TOML format. Enter a single MCP server config or use the [mcp_servers.<id>] format",
      ),
    ).toBeInTheDocument();
    expect(upsertMock).not.toHaveBeenCalled();
  });

  it("clears the TOML error once the text is valid again", async () => {
    render(
      <McpFormModal onSave={vi.fn()} onClose={vi.fn()} defaultFormat="toml" />,
    );
    const editor = screen.getByTestId("config-editor");
    const error = "MCP servers of type stdio must include a command field";

    fireEvent.change(editor, {
      target: { value: '[mcp_servers.demo]\ntype = "stdio"\n' },
    });
    expect(await screen.findByText(error)).toBeInTheDocument();

    fireEvent.change(editor, {
      target: {
        value: '[mcp_servers.demo]\ntype = "stdio"\ncommand = "npx"\n',
      },
    });
    await waitFor(() => expect(screen.queryByText(error)).toBeNull());
  });

  it.each<[TomlMcpErrorCode, { type?: string }, string]>([
    ["empty", {}, "TOML content cannot be empty"],
    [
      "unrecognizedFormat",
      {},
      "Unrecognized TOML format. Enter a single MCP server config or use the [mcp_servers.<id>] format",
    ],
    ["notObject", {}, "The server config must be a TOML table"],
    [
      "commandRequired",
      {},
      "MCP servers of type stdio must include a command field",
    ],
    [
      "urlRequired",
      { type: "sse" },
      "MCP servers of type sse must include a url field",
    ],
    ["unsupportedType", { type: "ws" }, "Unsupported MCP server type: ws"],
  ])("formatTomlError translates %s", (code, params, expected) => {
    const { result } = renderHook(() => useMcpValidation());
    expect(
      result.current.formatTomlError(new TomlMcpError(code, "detail", params)),
    ).toBe(expected);
  });

  it("uses the Japanese text when the UI is Japanese", async () => {
    await i18n.changeLanguage("ja");
    const { result, unmount } = renderHook(() => useMcpValidation());
    const message = result.current.formatTomlError(
      new TomlMcpError("urlRequired", "detail", { type: "http" }),
    );
    unmount();
    await i18n.changeLanguage("en");

    expect(message).toBe(
      "http タイプの MCP サーバーには url フィールドが必要です",
    );
  });
});
