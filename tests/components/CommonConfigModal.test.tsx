import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { CommonConfigModal } from "@/components/providers/forms/CommonConfigModal";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    title,
    children,
    footer,
  }: {
    isOpen: boolean;
    title: string;
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) =>
    isOpen ? (
      <div>
        <h1>{title}</h1>
        {children}
        {footer}
      </div>
    ) : null,
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
    language,
  }: {
    value: string;
    onChange: (v: string) => void;
    language: string;
  }) => (
    <textarea
      aria-label={`editor-${language}`}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));

describe("CommonConfigModal (FE-PROV-18)", () => {
  it("draft mode saves through onSave and closes only when accepted", async () => {
    const onSave = vi.fn().mockReturnValueOnce(false).mockReturnValue(true);
    const onClose = vi.fn();
    render(
      <CommonConfigModal
        isOpen
        onClose={onClose}
        title="Codex snippet"
        value=""
        language="toml"
        placeholder=""
        onSave={onSave}
      />,
    );
    expect(
      screen.getByText("No common config snippet yet"),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("editor-toml"), {
      target: { value: "model = 'x'" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onSave).toHaveBeenCalledWith("model = 'x'"));
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it("draft mode Cancel discards the draft", () => {
    const onSave = vi.fn();
    const onClose = vi.fn();
    render(
      <CommonConfigModal
        isOpen
        onClose={onClose}
        title="Gemini snippet"
        value='{"A":"1"}'
        language="json"
        placeholder=""
        onSave={onSave}
      />,
    );
    fireEvent.change(screen.getByLabelText("editor-json"), {
      target: { value: "{}" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onSave).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("Claude uses the same draft mode: typing saves nothing, Extract fills the draft (CCS-085)", async () => {
    const onSave = vi.fn().mockResolvedValue(true);
    const onClose = vi.fn();
    const onExtract = vi.fn().mockResolvedValue('{"env":{"A":"1"}}');
    render(
      <CommonConfigModal
        isOpen
        onClose={onClose}
        title="Claude snippet"
        value="{}"
        language="json"
        placeholder=""
        onSave={onSave}
        onExtract={onExtract}
        extractLabel="Extract"
      />,
    );
    fireEvent.change(screen.getByLabelText("editor-json"), {
      target: { value: '{"env":{}}' },
    });
    expect(onSave).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Extract" }));
    await waitFor(() =>
      expect(screen.getByLabelText("editor-json")).toHaveValue(
        '{"env":{"A":"1"}}',
      ),
    );
    expect(onSave).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(onSave).toHaveBeenCalledWith('{"env":{"A":"1"}}'),
    );
    expect(onSave).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });
});
