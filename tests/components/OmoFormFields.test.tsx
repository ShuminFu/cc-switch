import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const readLocal = vi.hoisted(() => ({ mutateAsync: vi.fn() }));
const readSlimLocal = vi.hoisted(() => ({ mutateAsync: vi.fn() }));
vi.mock("@/lib/query/omo", () => ({
  useReadOmoLocalFile: () => readLocal,
  useReadOmoSlimLocalFile: () => readSlimLocal,
}));
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

import { OmoFormFields } from "@/components/providers/forms/OmoFormFields";

function setup(
  props: Partial<React.ComponentProps<typeof OmoFormFields>> = {},
) {
  const handlers = {
    onAgentsChange: vi.fn(),
    onCategoriesChange: vi.fn(),
    onOtherFieldsStrChange: vi.fn(),
  };
  render(
    <OmoFormFields
      modelOptions={[
        { value: "anthropic/claude-opus-4-8", label: "Opus" },
        { value: "openai/gpt-5.5", label: "GPT-5.5" },
      ]}
      agents={{}}
      categories={{}}
      otherFieldsStr=""
      {...handlers}
      {...props}
    />,
  );
  return handlers;
}

describe("OmoFormFields component (QA-07)", () => {
  beforeEach(() => {
    readLocal.mutateAsync.mockReset();
    readSlimLocal.mutateAsync.mockReset();
  });

  it("renders the agent, category and other-fields sections", () => {
    setup();
    expect(screen.getByText("omo.mainAgents")).toBeInTheDocument();
    expect(screen.getByText("omo.subAgents")).toBeInTheDocument();
    expect(screen.getByText("omo.categories")).toBeInTheDocument();
    expect(screen.getByText("omo.otherFieldsJson")).toBeInTheDocument();
  });

  it("slim mode has no categories", () => {
    setup({
      isSlim: true,
      categories: undefined,
      onCategoriesChange: undefined,
    });
    expect(screen.queryByText("omo.categories")).toBeNull();
  });

  it("fills recommended models by suffix match", () => {
    const { onAgentsChange } = setup();
    fireEvent.click(screen.getByText("omo.fillRecommended"));
    const agents = onAgentsChange.mock.calls[0][0];
    expect(agents.sisyphus).toEqual({ model: "anthropic/claude-opus-4-8" });
    expect(agents.hephaestus).toEqual({ model: "openai/gpt-5.5" });
  });

  it("does not overwrite models that are already set", () => {
    const { onAgentsChange } = setup({
      agents: { sisyphus: { model: "openai/gpt-5.5" } },
    });
    fireEvent.click(screen.getByText("omo.fillRecommended"));
    expect(onAgentsChange.mock.calls[0][0].sisyphus).toEqual({
      model: "openai/gpt-5.5",
    });
  });

  it("warns instead of filling when no models are enabled", () => {
    const { onAgentsChange } = setup({ modelOptions: [] });
    fireEvent.click(screen.getByText("omo.fillRecommended"));
    expect(toastMock.warning).toHaveBeenCalledWith(
      "omo.noEnabledModelsWarning",
    );
    expect(onAgentsChange).not.toHaveBeenCalled();
  });

  it("imports the local OMO file, replacing agents, categories and other fields", async () => {
    readLocal.mutateAsync.mockResolvedValue({
      agents: { oracle: { model: "openai/gpt-5.5" } },
      categories: { quick: { model: "anthropic/claude-opus-4-8" } },
      otherFields: { theme: "dark" },
      filePath: "/home/u/.config/opencode/oh-my-opencode.json",
    });
    const h = setup();
    fireEvent.click(screen.getByText("omo.importLocal"));
    await waitFor(() =>
      expect(h.onAgentsChange).toHaveBeenCalledWith({
        oracle: { model: "openai/gpt-5.5" },
      }),
    );
    expect(h.onCategoriesChange).toHaveBeenCalledWith({
      quick: { model: "anthropic/claude-opus-4-8" },
    });
    expect(h.onOtherFieldsStrChange).toHaveBeenCalledWith(
      JSON.stringify({ theme: "dark" }, null, 2),
    );
    expect(toastMock.success).toHaveBeenCalledWith(
      "omo.importLocalReplaceSuccess",
    );
    expect(readSlimLocal.mutateAsync).not.toHaveBeenCalled();
  });

  it("slim mode imports from the slim file and reports failures", async () => {
    readSlimLocal.mutateAsync.mockRejectedValue(new Error("missing"));
    setup({
      isSlim: true,
      categories: undefined,
      onCategoriesChange: undefined,
    });
    fireEvent.click(screen.getByText("omo.importLocal"));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("omo.importLocalFailed"),
    );
    expect(readLocal.mutateAsync).not.toHaveBeenCalled();
  });

  it("section headers toggle and expose their state", () => {
    setup();
    const header = screen.getByRole("button", { name: /omo.mainAgents/ });
    expect(header).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(header);
    // the header is re-created on render, so query it again
    expect(
      screen.getByRole("button", { name: /omo.mainAgents/ }),
    ).toHaveAttribute("aria-expanded", "false");
  });
});
