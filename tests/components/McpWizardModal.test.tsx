import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import McpWizardModal from "@/components/mcp/McpWizardModal";

const i18nMock = vi.hoisted(() => {
  const value = { t: (key: string) => key, i18n: { language: "en" } };
  return { useTranslation: () => value };
});
vi.mock("react-i18next", () => i18nMock);

const toastMock = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock("@/lib/toast", () => ({ toast: toastMock }));

const type = (placeholder: string, value: string) =>
  fireEvent.change(screen.getByPlaceholderText(placeholder), {
    target: { value },
  });

describe("McpWizardModal", () => {
  it("builds a stdio server from command, args and env", () => {
    const onApply = vi.fn();
    const onClose = vi.fn();
    render(<McpWizardModal isOpen onClose={onClose} onApply={onApply} />);

    // Validation: id, then command.
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(toastMock.error).toHaveBeenCalledWith("mcp.error.idRequired", {
      duration: 3000,
    });
    type("mcp.form.titlePlaceholder", " fetch ");
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(toastMock.error).toHaveBeenCalledWith("mcp.error.commandRequired", {
      duration: 3000,
    });

    type("mcp.wizard.commandPlaceholder", "uvx");
    type("mcp.wizard.argsPlaceholder", "mcp-server-fetch\n\n--verbose");
    type("mcp.wizard.envPlaceholder", "TOKEN=abc\nnot-a-pair\n=x\nDEBUG = 1");
    fireEvent.click(screen.getByText("mcp.wizard.apply"));

    expect(onApply).toHaveBeenCalledTimes(1);
    const [title, json] = onApply.mock.calls[0];
    expect(title).toBe("fetch");
    expect(JSON.parse(json)).toEqual({
      type: "stdio",
      command: "uvx",
      args: ["mcp-server-fetch", "--verbose"],
      env: { TOKEN: "abc", DEBUG: "1" },
    });
    expect(onClose).toHaveBeenCalled();
  });

  it("builds an http server with headers and supports Cmd+Enter", () => {
    const onApply = vi.fn();
    render(<McpWizardModal isOpen onClose={vi.fn()} onApply={onApply} />);
    type("mcp.form.titlePlaceholder", "remote");
    fireEvent.click(screen.getByLabelText(/mcp.wizard.typeHttp/));
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(toastMock.error).toHaveBeenCalledWith("mcp.wizard.urlRequired", {
      duration: 3000,
    });

    type("mcp.wizard.urlPlaceholder", "https://mcp.example.com");
    type(
      "mcp.wizard.headersPlaceholder",
      "Authorization: Bearer x\nX-Id=7\nbroken",
    );
    fireEvent.keyDown(
      screen.getByPlaceholderText("mcp.wizard.urlPlaceholder"),
      {
        key: "Enter",
        metaKey: true,
      },
    );
    expect(JSON.parse(onApply.mock.calls[0][1])).toEqual({
      type: "http",
      url: "https://mcp.example.com",
      headers: { Authorization: "Bearer x", "X-Id": "7" },
    });
  });

  it("seeds an sse server from the initial spec", () => {
    const onApply = vi.fn();
    render(
      <McpWizardModal
        isOpen
        onClose={vi.fn()}
        onApply={onApply}
        initialTitle="events"
        initialServer={{
          type: "sse",
          url: "https://sse.example.com",
          headers: { A: "1" },
        }}
      />,
    );
    expect(
      screen.getByDisplayValue("https://sse.example.com"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(onApply).toHaveBeenCalledWith(
      "events",
      JSON.stringify(
        { type: "sse", url: "https://sse.example.com", headers: { A: "1" } },
        null,
        2,
      ),
    );
  });

  it("seeds a stdio server from the initial spec and cancels", () => {
    const onClose = vi.fn();
    render(
      <McpWizardModal
        isOpen
        onClose={onClose}
        onApply={vi.fn()}
        initialTitle="local"
        initialServer={{
          command: "npx",
          args: ["-y", "pkg"],
          env: { K: "V" },
        }}
      />,
    );
    expect(screen.getByDisplayValue("npx")).toBeInTheDocument();
    expect(screen.getByDisplayValue("K=V")).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText(/mcp.wizard.typeSse/));
    fireEvent.click(screen.getByLabelText(/mcp.wizard.typeStdio/));
    fireEvent.click(screen.getByText("common.cancel"));
    expect(onClose).toHaveBeenCalled();
  });
});
