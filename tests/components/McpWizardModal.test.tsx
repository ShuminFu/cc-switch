import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import McpWizardModal from "@/components/mcp/McpWizardModal";
import type { McpServerSpec } from "@/types";

vi.mock("sonner", () => ({ toast: { error: vi.fn(), success: vi.fn() } }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
}));

const stdioServer: McpServerSpec = {
  type: "stdio",
  command: "npx",
  args: ["-y", "server"],
  env: { TOKEN: "abc" },
  cwd: "/work/project",
  timeout: 30000,
};

describe("McpWizardModal", () => {
  const onApply = vi.fn();
  const onClose = vi.fn();

  beforeEach(() => {
    onApply.mockReset();
    onClose.mockReset();
  });

  const renderWizard = (props: Partial<Parameters<typeof McpWizardModal>[0]>) =>
    render(
      <McpWizardModal
        isOpen
        onClose={onClose}
        onApply={onApply}
        initialTitle="existing"
        initialServer={stdioServer}
        {...props}
      />,
    );

  const appliedSpec = () => {
    expect(onApply).toHaveBeenCalledTimes(1);
    return JSON.parse(onApply.mock.calls[0][1]) as McpServerSpec;
  };

  it("keeps cwd and unknown keys when applied unchanged", () => {
    renderWizard({});
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(appliedSpec()).toEqual(stdioServer);
  });

  it("edits cwd through its own input", () => {
    renderWizard({});
    const cwd = screen.getByPlaceholderText("mcp.wizard.cwdPlaceholder");
    expect(cwd).toHaveValue("/work/project");
    fireEvent.change(cwd, { target: { value: "/other" } });
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(appliedSpec().cwd).toBe("/other");
  });

  it("drops stdio-only keys when switching to http", () => {
    renderWizard({});
    fireEvent.click(screen.getByDisplayValue("http"));
    fireEvent.change(screen.getByPlaceholderText("mcp.wizard.urlPlaceholder"), {
      target: { value: "https://mcp.example.com" },
    });
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(appliedSpec()).toEqual({
      type: "http",
      url: "https://mcp.example.com",
      timeout: 30000,
    });
  });

  it("locks the title in edit mode and applies the original id", () => {
    renderWizard({ lockTitle: true });
    const title = screen.getByPlaceholderText("mcp.form.titlePlaceholder");
    expect(title).toBeDisabled();
    fireEvent.change(title, { target: { value: "renamed" } });
    fireEvent.click(screen.getByText("mcp.wizard.apply"));
    expect(onApply.mock.calls[0][0]).toBe("existing");
  });
});
