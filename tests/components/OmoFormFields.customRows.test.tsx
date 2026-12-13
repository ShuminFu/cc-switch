import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { Profiler, useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { OmoFormFields } from "@/components/providers/forms/OmoFormFields";
import { OMO_BUILTIN_AGENTS } from "@/types/omo";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-065: custom OMO agent/category rows must survive their first edits, and
 * OMO Slim must not re-render in a loop.
 */

type Store = Record<string, Record<string, unknown>>;

if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = () => {};
}

const MODEL_OPTIONS = [
  { value: "prov/model-a", label: "Model A" },
  { value: "prov/model-b", label: "Model B" },
];

function Harness({
  isSlim = false,
  onAgents,
  onCategories,
}: {
  isSlim?: boolean;
  onAgents: (v: Store) => void;
  onCategories: (v: Store) => void;
}) {
  const [agents, setAgents] = useState<Store>({});
  const [categories, setCategories] = useState<Store>({});
  return (
    <OmoFormFields
      modelOptions={MODEL_OPTIONS}
      agents={agents}
      onAgentsChange={(next) => {
        onAgents(next);
        setAgents(next);
      }}
      categories={isSlim ? undefined : categories}
      onCategoriesChange={
        isSlim
          ? undefined
          : (next) => {
              onCategories(next);
              setCategories(next);
            }
      }
      otherFieldsStr=""
      onOtherFieldsStrChange={() => {}}
      isSlim={isSlim}
    />
  );
}

function renderHarness(isSlim = false) {
  const onAgents = vi.fn();
  const onCategories = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <Harness
        isSlim={isSlim}
        onAgents={onAgents}
        onCategories={onCategories}
      />
    </QueryClientProvider>,
  );
  return { onAgents, onCategories };
}

type Scope = "agent" | "category";

const SCOPES: Array<{
  scope: Scope;
  addIndex: number;
  placeholder: string;
  calls: (h: ReturnType<typeof renderHarness>) => ReturnType<typeof vi.fn>;
}> = [
  {
    scope: "agent",
    addIndex: 0,
    placeholder: "agent key",
    calls: (h) => h.onAgents,
  },
  {
    scope: "category",
    addIndex: 1,
    placeholder: "category key",
    calls: (h) => h.onCategories,
  },
];

const rows = (scope: Scope) =>
  screen.queryAllByTestId(`omo-custom-row-${scope}`);

function addCustomRow(addIndex: number) {
  fireEvent.click(screen.getAllByRole("button", { name: "Custom" })[addIndex]);
}

function commitKey(scope: Scope, placeholder: string, key: string) {
  const input = within(rows(scope)[0]).getByPlaceholderText(placeholder);
  fireEvent.change(input, { target: { value: key } });
  fireEvent.blur(input);
}

async function pickModel(container: HTMLElement, label: string) {
  fireEvent.click(within(container).getByRole("combobox"));
  fireEvent.click(await screen.findByRole("option", { name: label }));
}

describe("OmoFormFields custom rows (CCS-065)", () => {
  describe.each(SCOPES)(
    "custom $scope",
    ({ scope, addIndex, placeholder, calls }) => {
      it("add → type key → blur → pick model keeps one row and saves it", async () => {
        const h = renderHarness();
        addCustomRow(addIndex);
        expect(rows(scope)).toHaveLength(1);

        commitKey(scope, placeholder, "my-key");
        expect(rows(scope)).toHaveLength(1);

        await pickModel(rows(scope)[0], "Model A");

        await waitFor(() =>
          expect(calls(h)).toHaveBeenLastCalledWith({
            "my-key": { model: "prov/model-a" },
          }),
        );
        expect(rows(scope)).toHaveLength(1);
        expect(
          within(rows(scope)[0]).getByPlaceholderText(placeholder),
        ).toHaveValue("my-key");
      });

      it("picking a model before the key keeps the draft and saves after the key is committed", async () => {
        const h = renderHarness();
        addCustomRow(addIndex);

        await pickModel(rows(scope)[0], "Model B");
        expect(rows(scope)).toHaveLength(1);
        expect(within(rows(scope)[0]).getByRole("combobox")).toHaveTextContent(
          "Model B",
        );

        commitKey(scope, placeholder, "late-key");
        await waitFor(() =>
          expect(calls(h)).toHaveBeenLastCalledWith({
            "late-key": { model: "prov/model-b" },
          }),
        );
        expect(rows(scope)).toHaveLength(1);
      });
    },
  );

  it("changing a built-in agent's model keeps a half-filled custom row", async () => {
    const h = renderHarness();
    addCustomRow(0);
    commitKey("agent", "agent key", "draft-agent");
    expect(rows("agent")).toHaveLength(1);

    // First combobox in the form belongs to the first built-in agent.
    const builtinKey = OMO_BUILTIN_AGENTS[0].key;
    fireEvent.click(screen.getAllByRole("combobox")[0]);
    fireEvent.click(await screen.findByRole("option", { name: "Model A" }));

    await waitFor(() =>
      expect(h.onAgents).toHaveBeenLastCalledWith({
        [builtinKey]: { model: "prov/model-a" },
      }),
    );
    expect(rows("agent")).toHaveLength(1);
    expect(
      within(rows("agent")[0]).getByPlaceholderText("agent key"),
    ).toHaveValue("draft-agent");
  });

  it("changing a built-in category's model keeps a half-filled custom category row", async () => {
    const h = renderHarness();
    addCustomRow(1);
    commitKey("category", "category key", "draft-cat");

    // Custom category rows render after the built-in categories, so the
    // combobox right before the custom row belongs to the last built-in one.
    const all = screen.getAllByRole("combobox");
    const customCatCombo = within(rows("category")[0]).getByRole("combobox");
    fireEvent.click(all[all.indexOf(customCatCombo) - 1]);
    fireEvent.click(await screen.findByRole("option", { name: "Model A" }));

    await waitFor(() => expect(h.onCategories).toHaveBeenCalled());
    const lastCategories = h.onCategories.mock.calls.at(-1)?.[0] as Store;
    expect(Object.values(lastCategories)).toEqual([{ model: "prov/model-a" }]);
    expect(rows("category")).toHaveLength(1);
    expect(
      within(rows("category")[0]).getByPlaceholderText("category key"),
    ).toHaveValue("draft-cat");
  });

  it("OMO Slim does not re-render in a loop", async () => {
    let commits = 0;
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <Profiler id="omo" onRender={() => commits++}>
          <OmoFormFields
            modelOptions={MODEL_OPTIONS}
            agents={{}}
            onAgentsChange={() => {}}
            otherFieldsStr=""
            onOtherFieldsStrChange={() => {}}
            isSlim
          />
        </Profiler>
      </QueryClientProvider>,
    );
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    const settled = commits;
    expect(settled).toBeLessThan(5);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    expect(commits).toBe(settled);
  });
});
