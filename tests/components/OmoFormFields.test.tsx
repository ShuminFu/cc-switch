import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { OMO_BUILTIN_AGENTS, OMO_BUILTIN_CATEGORIES } from "@/types/omo";

const omoMocks = vi.hoisted(() => ({
  readLocal: vi.fn(),
  readSlimLocal: vi.fn(),
}));

vi.mock("@/lib/query/omo", () => ({
  useReadOmoLocalFile: () => ({
    mutateAsync: omoMocks.readLocal,
    isPending: false,
  }),
  useReadOmoSlimLocalFile: () => ({
    mutateAsync: omoMocks.readSlimLocal,
    isPending: false,
  }),
}));

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

import { OmoFormFields } from "@/components/providers/forms/OmoFormFields";

type Store = Record<string, Record<string, unknown>>;

/** Holds the stores like OpenCodeSection does and exposes the latest. */
const latest: { agents: Store; categories: Store; other: string } = {
  agents: {},
  categories: {},
  other: "",
};

function Harness({
  initialAgents = {},
  initialCategories = {},
  modelOptions = [{ value: "acme/alpha", label: "Alpha" }],
  isSlim = false,
}: {
  initialAgents?: Store;
  initialCategories?: Store;
  modelOptions?: Array<{ value: string; label: string }>;
  isSlim?: boolean;
}) {
  const [agents, setAgents] = useState<Store>(initialAgents);
  const [categories, setCategories] = useState<Store>(initialCategories);
  const [other, setOther] = useState("");
  latest.agents = agents;
  latest.categories = categories;
  latest.other = other;
  return (
    <OmoFormFields
      modelOptions={modelOptions}
      modelVariantsMap={{ "acme/alpha": ["fast"] }}
      agents={agents}
      onAgentsChange={setAgents}
      categories={categories}
      onCategoriesChange={setCategories}
      otherFieldsStr={other}
      onOtherFieldsStrChange={setOther}
      isSlim={isSlim}
    />
  );
}

const settingsButtons = () => screen.getAllByTitle("omo.advancedLabel");

describe("OmoFormFields sections (CCS-1211)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("renders one row per built-in agent and category", () => {
    render(<Harness />);
    expect(screen.getByText("omo.mainAgents")).toBeInTheDocument();
    expect(screen.getByText("omo.subAgents")).toBeInTheDocument();
    expect(screen.getByText("omo.categories")).toBeInTheDocument();
    expect(settingsButtons()).toHaveLength(
      OMO_BUILTIN_AGENTS.length + OMO_BUILTIN_CATEGORIES.length,
    );
  });

  it("hides categories in slim mode", () => {
    render(<Harness isSlim />);
    expect(screen.queryByText("omo.categories")).not.toBeInTheDocument();
    expect(screen.getByText("omo.slimOtherFieldsHint")).toBeInTheDocument();
  });

  it("commits valid advanced JSON and rejects invalid JSON", () => {
    const key = OMO_BUILTIN_AGENTS[0].key;
    render(<Harness initialAgents={{ [key]: { model: "acme/alpha" } }} />);
    fireEvent.click(settingsButtons()[0]);
    const editor = screen.getByPlaceholderText(/"temperature": 0.5/);

    fireEvent.change(editor, { target: { value: '{"top_p":0.5}' } });
    fireEvent.blur(editor);
    expect(latest.agents[key]).toEqual({ model: "acme/alpha", top_p: 0.5 });

    fireEvent.change(editor, { target: { value: "[1]" } });
    fireEvent.blur(editor);
    expect(toastMocks.error).toHaveBeenCalledWith("omo.advancedJsonInvalid");
    expect(latest.agents[key]).toEqual({ model: "acme/alpha", top_p: 0.5 });
  });

  it("adds an empty custom agent row and removes it", () => {
    render(<Harness />);
    const addButtons = screen.getAllByText("omo.custom");
    fireEvent.click(addButtons[0]);
    expect(screen.getByText("omo.customAgents")).toBeInTheDocument();
    expect(
      screen.getByPlaceholderText("omo.agentKeyPlaceholder"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
    expect(screen.queryByText("omo.customAgents")).not.toBeInTheDocument();
  });

  it("renames a stored custom agent and keeps its fields", () => {
    render(
      <Harness
        initialAgents={{ "old-name": { model: "acme/alpha", top_p: 1 } }}
      />,
    );
    const keyInput = screen.getByDisplayValue("old-name");
    fireEvent.change(keyInput, { target: { value: "new-name" } });
    fireEvent.blur(keyInput);
    expect(latest.agents).toEqual({
      "new-name": { model: "acme/alpha", top_p: 1 },
    });
  });

  it("lists stored custom categories and deletes them", () => {
    render(
      <Harness initialCategories={{ "my-cat": { model: "acme/alpha" } }} />,
    );
    expect(screen.getByDisplayValue("my-cat")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
    expect(latest.categories).toEqual({});
  });

  it("warns when no models are enabled for fill-recommended", () => {
    render(<Harness modelOptions={[]} />);
    fireEvent.click(screen.getByText("omo.fillRecommended"));
    expect(toastMocks.warning).toHaveBeenCalledWith(
      "omo.noEnabledModelsWarning",
    );
  });

  it("reports unmatched recommendations", () => {
    render(<Harness modelOptions={[{ value: "zzz", label: "Z" }]} />);
    fireEvent.click(screen.getByText("omo.fillRecommended"));
    expect(toastMocks.warning).toHaveBeenCalledWith(
      "omo.fillRecommendedNoMatch",
    );
  });

  it("replaces the form with the local file on import", async () => {
    omoMocks.readLocal.mockResolvedValue({
      agents: { custom: { model: "acme/alpha" } },
      categories: {},
      otherFields: { extra: 1 },
      filePath: "/home/u/.config/opencode/oh-my-opencode.json",
    });
    render(<Harness />);
    fireEvent.click(screen.getByText("omo.importLocal"));
    await waitFor(() =>
      expect(toastMocks.success).toHaveBeenCalledWith(
        "omo.importLocalReplaceSuccess",
      ),
    );
    expect(latest.agents).toEqual({ custom: { model: "acme/alpha" } });
    expect(JSON.parse(latest.other)).toEqual({ extra: 1 });
    expect(screen.getByText("oh-my-opencode.json")).toBeInTheDocument();
    expect(screen.getByDisplayValue("custom")).toBeInTheDocument();
  });

  it("reports a failed import", async () => {
    omoMocks.readLocal.mockRejectedValue(new Error("missing"));
    render(<Harness />);
    fireEvent.click(screen.getByText("omo.importLocal"));
    await waitFor(() =>
      expect(toastMocks.error).toHaveBeenCalledWith("omo.importLocalFailed"),
    );
  });

  it("previews other fields in the collapsed section badge", () => {
    render(<Harness />);
    const textarea = screen.getByPlaceholderText('{ "custom_key": "value" }');
    fireEvent.change(textarea, { target: { value: '{"a": 1}' } });
    expect(latest.other).toBe('{"a": 1}');
    // The textarea and the collapsed section's badge.
    expect(screen.getAllByText('{"a": 1}')).toHaveLength(2);
  });
});
