import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";

const validate = vi.fn();
const preview = vi.fn();
vi.mock("@/lib/api/proxyFeatures", () => ({
  proxyFeaturesApi: {
    validateModelRoutingRules: (...a: unknown[]) => validate(...a),
    previewModelRouting: (...a: unknown[]) => preview(...a),
  },
}));
vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({
    data: { currentProviderId: "a", providers: {} },
  }),
}));

import {
  ModelRoutingRulesEditor,
  normalizeRulesForSave,
} from "@/components/providers/forms/ModelRoutingRulesEditor";
import type { ModelRoutingRule } from "@/lib/api/proxyFeatures";

describe("normalizeRulesForSave (PRX-F1)", () => {
  it("trims fields and drops empty optionals", () => {
    expect(normalizeRulesForSave([])).toBeUndefined();
    expect(
      normalizeRulesForSave([
        {
          id: "r",
          match: "  claude-*  ",
          name: "  ",
          targetModel: " x ",
          providerOverride: "",
        },
      ]),
    ).toEqual([
      {
        id: "r",
        match: "claude-*",
        name: undefined,
        targetModel: "x",
        providerOverride: undefined,
      },
    ]);
  });
});

function Harness({ initial }: { initial: ModelRoutingRule[] }) {
  const [rules, setRules] = useState(initial);
  return (
    <>
      <ModelRoutingRulesEditor
        appId="claude"
        providerId="a"
        rules={rules}
        onChange={setRules}
      />
      <output data-testid="count">{rules.length}</output>
    </>
  );
}

describe("ModelRoutingRulesEditor (PRX-F1)", () => {
  it("adds rules and shows backend validation errors inline", async () => {
    validate.mockResolvedValue([
      { index: 0, code: "invalid_regex", message: "bad regex" },
    ]);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Harness
          initial={[
            { id: "r1", match: "(", matchType: "regex", targetModel: "x" },
          ]}
        />
      </QueryClientProvider>,
    );
    const rule = screen.getByTestId("routing-rule-0");
    await waitFor(() => expect(validate).toHaveBeenCalled());
    await waitFor(() =>
      expect(rule.textContent).toMatch(/bad regex|正则表达式无效/),
    );

    const addButton = screen
      .getAllByRole("button")
      .find((b) =>
        /添加规则|Add rule|modelRouting\.add/.test(b.textContent ?? ""),
      );
    fireEvent.click(addButton!);
    expect(screen.getByTestId("count").textContent).toBe("2");
  });
});
