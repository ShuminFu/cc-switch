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

  // REF-26: per-row editing behaviour pinned before the split into a state
  // hook and presentational parts.
  it("merges advanced JSON into an agent, keeping its model", () => {
    const { onAgentsChange } = setup({
      agents: { sisyphus: { model: "openai/gpt-5.5" } },
    });
    fireEvent.click(screen.getAllByTitle("omo.advancedLabel")[0]);
    const editor = screen.getByLabelText("a11y.advancedJson");
    fireEvent.change(editor, {
      target: { value: '{"temperature":0.2,"model":"ignored"}' },
    });
    fireEvent.blur(editor);
    expect(onAgentsChange).toHaveBeenLastCalledWith({
      sisyphus: { model: "openai/gpt-5.5", temperature: 0.2 },
    });
  });

  it("rejects invalid advanced JSON and clears it back to the model", () => {
    const { onAgentsChange } = setup({
      agents: { sisyphus: { model: "openai/gpt-5.5", temperature: 1 } },
    });
    fireEvent.click(screen.getAllByTitle("omo.advancedLabel")[0]);
    const editor = screen.getByLabelText("a11y.advancedJson");
    expect((editor as HTMLTextAreaElement).value).toContain("temperature");

    fireEvent.change(editor, { target: { value: "[1, 2" } });
    fireEvent.blur(editor);
    expect(toastMock.error).toHaveBeenCalledWith("omo.advancedJsonInvalid");
    expect(onAgentsChange).not.toHaveBeenCalled();

    fireEvent.change(editor, { target: { value: "" } });
    fireEvent.blur(editor);
    expect(onAgentsChange).toHaveBeenLastCalledWith({
      sisyphus: { model: "openai/gpt-5.5" },
    });
  });

  it("clears an agent's model from the model picker", () => {
    const { onAgentsChange } = setup({
      agents: { sisyphus: { model: "openai/gpt-5.5" } },
    });
    const trigger = screen.getByRole("button", { name: /GPT-5.5/ });
    fireEvent.click(trigger.querySelector("svg")!);
    expect(onAgentsChange).toHaveBeenLastCalledWith({});
  });

  it("marks a configured model that is not enabled", () => {
    setup({ agents: { sisyphus: { model: "legacy/model" } } });
    expect(
      screen.getByRole("button", { name: /omo.currentValueNotEnabled/ }),
    ).toBeInTheDocument();
  });

  it("shows the variant picker for models with variants", () => {
    setup({
      modelVariantsMap: { "openai/gpt-5.5": ["high", "low"] },
      agents: {
        sisyphus: { model: "openai/gpt-5.5", variant: "high" },
        oracle: { model: "openai/gpt-5.5", variant: "gone" },
      },
    });
    const pickers = screen.getAllByLabelText("a11y.modelVariant");
    expect(pickers).toHaveLength(2);
    expect(pickers.map((p) => p.getAttribute("title"))).toEqual(
      expect.arrayContaining(["high", "omo.currentValueUnavailable"]),
    );
  });

  it("adds, names and removes a custom agent", () => {
    const { onAgentsChange } = setup();
    fireEvent.click(screen.getAllByText("omo.custom")[0]);
    const keyInput = screen.getByLabelText("omo.agentKeyPlaceholder");
    fireEvent.change(keyInput, { target: { value: "reviewer" } });
    fireEvent.blur(keyInput);
    // a custom agent without a model is not written yet
    expect(onAgentsChange).toHaveBeenLastCalledWith({});

    fireEvent.click(screen.getByRole("button", { name: "a11y.delete" }));
    expect(
      screen.queryByLabelText("omo.agentKeyPlaceholder"),
    ).not.toBeInTheDocument();
  });

  it("lists existing custom agents and categories and removes one", () => {
    const { onAgentsChange, onCategoriesChange } = setup({
      agents: {
        sisyphus: { model: "openai/gpt-5.5" },
        reviewer: { model: "openai/gpt-5.5", temperature: 0.1 },
      },
      categories: { "my-cat": { model: "anthropic/claude-opus-4-8" } },
    });
    expect(screen.getByText("omo.customAgents")).toBeInTheDocument();
    expect(screen.getByText("omo.customCategories")).toBeInTheDocument();
    expect(screen.getByDisplayValue("reviewer")).toBeInTheDocument();
    expect(screen.getByDisplayValue("my-cat")).toBeInTheDocument();

    // rename the custom agent: the entry moves to the new key
    const agentKey = screen.getByDisplayValue("reviewer");
    fireEvent.change(agentKey, { target: { value: "critic" } });
    fireEvent.blur(agentKey);
    expect(onAgentsChange).toHaveBeenLastCalledWith({
      sisyphus: { model: "openai/gpt-5.5" },
      critic: { model: "openai/gpt-5.5", temperature: 0.1 },
    });

    const deletes = screen.getAllByRole("button", { name: "a11y.delete" });
    fireEvent.click(deletes[deletes.length - 1]);
    expect(onCategoriesChange).toHaveBeenLastCalledWith({});
  });

  it("adds a custom category row", () => {
    setup();
    fireEvent.click(screen.getAllByText("omo.custom")[1]);
    expect(
      screen.getByLabelText("omo.categoryKeyPlaceholder"),
    ).toBeInTheDocument();
  });

  it("shows the other-fields preview badge and edits the JSON", () => {
    const { onOtherFieldsStrChange } = setup({
      otherFieldsStr: '{ "theme": "dark" }',
    });
    expect(
      screen
        .getAllByText('{ "theme": "dark" }')
        .some((el) => el.tagName !== "TEXTAREA"),
    ).toBe(true);
    fireEvent.click(
      screen.getByRole("button", { name: /omo.otherFieldsJson/ }),
    );
    fireEvent.change(screen.getByLabelText("omo.otherFields"), {
      target: { value: "{}" },
    });
    expect(onOtherFieldsStrChange).toHaveBeenCalledWith("{}");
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
