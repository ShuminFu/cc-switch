import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import McpWizardModal from "@/components/mcp/McpWizardModal";

const { toastMock } = vi.hoisted(() => ({
  toastMock: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("sonner", () => ({ toast: toastMock }));

type Props = ComponentProps<typeof McpWizardModal>;

function renderWizard(overrides: Partial<Props> = {}) {
  const props: Props = {
    isOpen: true,
    onClose: vi.fn(),
    onApply: vi.fn(),
    ...overrides,
  };
  const view = render(<McpWizardModal {...props} />);
  return { props, ...view };
}

const field = (placeholder: string) => screen.getByPlaceholderText(placeholder);
const type = (placeholder: string, value: string) =>
  fireEvent.change(field(placeholder), { target: { value } });
const apply = () =>
  fireEvent.click(screen.getByRole("button", { name: "mcp.wizard.apply" }));
const appliedJson = (onApply: Props["onApply"]) =>
  JSON.parse((onApply as ReturnType<typeof vi.fn>).mock.calls[0][1]);

describe("McpWizardModal (QA-09)", () => {
  beforeEach(() => {
    toastMock.error.mockReset();
  });

  it("builds a stdio server from command, args and env", () => {
    const { props } = renderWizard();
    expect(
      screen.getByRole("radio", { name: "mcp.wizard.typeStdio" }),
    ).toBeChecked();

    type("mcp.form.titlePlaceholder", "  fs  ");
    type("mcp.wizard.commandPlaceholder", " npx ");
    type("mcp.wizard.argsPlaceholder", "-y\n\n @mcp/fs \n");
    type(
      "mcp.wizard.envPlaceholder",
      "ROOT = /tmp\nnot-a-pair\n=novalue\nEMPTY=",
    );
    expect(screen.getByText("mcp.wizard.preview")).toBeInTheDocument();

    apply();
    expect(props.onApply).toHaveBeenCalledWith("fs", expect.any(String));
    expect(appliedJson(props.onApply)).toEqual({
      type: "stdio",
      command: "npx",
      args: ["-y", "@mcp/fs"],
      env: { ROOT: "/tmp", EMPTY: "" },
    });
    expect(props.onClose).toHaveBeenCalled();
  });

  it("omits env when no line is a KEY=VALUE pair", () => {
    const { props } = renderWizard();
    type("mcp.form.titlePlaceholder", "x");
    type("mcp.wizard.commandPlaceholder", "run");
    type("mcp.wizard.envPlaceholder", "garbage");
    apply();
    expect(appliedJson(props.onApply)).toEqual({
      type: "stdio",
      command: "run",
    });
  });

  it("builds an http server and parses both header syntaxes", () => {
    const { props } = renderWizard();
    fireEvent.click(screen.getByRole("radio", { name: "mcp.wizard.typeHttp" }));
    type("mcp.form.titlePlaceholder", "remote");
    type("mcp.wizard.urlPlaceholder", " https://mcp.example.com/mcp ");
    type(
      "mcp.wizard.headersPlaceholder",
      "Authorization: Bearer a=b\nX-Key=1:2\n:bad\njunk",
    );
    apply();
    expect(appliedJson(props.onApply)).toEqual({
      type: "http",
      url: "https://mcp.example.com/mcp",
      headers: { Authorization: "Bearer a=b", "X-Key": "1:2" },
    });
  });

  it("builds an sse server without headers", () => {
    const { props } = renderWizard();
    fireEvent.click(screen.getByRole("radio", { name: "mcp.wizard.typeSse" }));
    type("mcp.form.titlePlaceholder", "events");
    type("mcp.wizard.urlPlaceholder", "https://mcp.example.com/sse");
    type("mcp.wizard.headersPlaceholder", "nothing-useful");
    apply();
    expect(appliedJson(props.onApply)).toEqual({
      type: "sse",
      url: "https://mcp.example.com/sse",
    });
  });

  it.each([
    ["title", {}, "mcp.error.idRequired"],
    ["command", { title: "t" }, "mcp.error.commandRequired"],
    ["url", { title: "t", http: true }, "mcp.wizard.urlRequired"],
  ] as const)("requires a %s", (_name, setup, message) => {
    const { props } = renderWizard();
    if ("http" in setup) {
      fireEvent.click(
        screen.getByRole("radio", { name: "mcp.wizard.typeHttp" }),
      );
    }
    if ("title" in setup) type("mcp.form.titlePlaceholder", setup.title);
    apply();
    expect(toastMock.error).toHaveBeenCalledWith(message, { duration: 3000 });
    expect(props.onApply).not.toHaveBeenCalled();
  });

  it("applies with Cmd+Enter", () => {
    const { props } = renderWizard();
    type("mcp.form.titlePlaceholder", "fs");
    type("mcp.wizard.commandPlaceholder", "npx");
    fireEvent.keyDown(field("mcp.wizard.commandPlaceholder"), {
      key: "Enter",
      metaKey: true,
    });
    expect(props.onApply).toHaveBeenCalledTimes(1);
    // Plain Enter does nothing.
    fireEvent.keyDown(field("mcp.form.titlePlaceholder"), { key: "Enter" });
    expect(props.onApply).toHaveBeenCalledTimes(1);
  });

  it("seeds the form from an existing stdio server", () => {
    renderWizard({
      initialTitle: "fs",
      initialServer: {
        type: "stdio",
        command: "npx",
        args: ["-y", "pkg"],
        env: { A: "1" },
      },
    });
    expect(field("mcp.form.titlePlaceholder")).toHaveValue("fs");
    expect(field("mcp.wizard.commandPlaceholder")).toHaveValue("npx");
    expect(field("mcp.wizard.argsPlaceholder")).toHaveValue("-y\npkg");
    expect(field("mcp.wizard.envPlaceholder")).toHaveValue("A=1");
  });

  it("seeds the form from an existing url server and infers http", () => {
    renderWizard({
      initialTitle: "remote",
      initialServer: {
        url: "https://mcp.example.com",
        headers: { Authorization: "Bearer x" },
      } as Props["initialServer"],
    });
    expect(
      screen.getByRole("radio", { name: "mcp.wizard.typeHttp" }),
    ).toBeChecked();
    expect(field("mcp.wizard.urlPlaceholder")).toHaveValue(
      "https://mcp.example.com",
    );
    expect(field("mcp.wizard.headersPlaceholder")).toHaveValue(
      "Authorization: Bearer x",
    );
  });

  it("cancel resets the form and closes", () => {
    const { props, rerender } = renderWizard();
    type("mcp.form.titlePlaceholder", "draft");
    fireEvent.click(screen.getByRole("radio", { name: "mcp.wizard.typeSse" }));
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(props.onClose).toHaveBeenCalled();
    expect(props.onApply).not.toHaveBeenCalled();

    rerender(<McpWizardModal {...props} isOpen={false} />);
    rerender(<McpWizardModal {...props} isOpen />);
    expect(field("mcp.form.titlePlaceholder")).toHaveValue("");
    expect(
      screen.getByRole("radio", { name: "mcp.wizard.typeStdio" }),
    ).toBeChecked();
  });
});
