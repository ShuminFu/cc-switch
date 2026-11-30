import { describe, expect, it } from "vitest";
import {
  diffPrices,
  modelsDevRows,
  renderDiffMarkdown,
  type PriceRow,
} from "../../scripts/lib/price-diff.mjs";

const builtin: PriceRow[] = [
  {
    model_id: "claude-opus-4-8",
    display_name: "Claude Opus 4.8",
    input: "5",
    output: "25",
    cache_read: "0.50",
    cache_creation: "6.25",
  },
  {
    model_id: "gpt-5.5",
    input: "5",
    output: "30",
    cache_read: "0.5",
    cache_creation: "0",
  },
  { model_id: "local-only", input: "1", output: "1" },
];

const modelsDev = {
  bedrock: {
    models: {
      "claude-opus-4-8": {
        cost: { input: 7, output: 30, cache_read: 0.5, cache_write: 6.25 },
      },
    },
  },
  anthropic: {
    models: {
      "claude-opus-4-8": {
        name: "Claude Opus 4.8",
        cost: { input: 6, output: 25, cache_read: 0.5, cache_write: 6.25 },
      },
    },
  },
  openai: {
    models: {
      // Same price written differently: not a difference.
      "GPT-5.5": { cost: { input: 5.0, output: 30, cache_read: 0.5 } },
      "brand-new": { cost: { input: 1, output: 2 } },
      "no-price": {},
    },
  },
};

describe("CO-05: models.dev price diff", () => {
  it("prefers the model family's origin provider", () => {
    const rows = modelsDevRows(modelsDev);
    const opus = rows.find((r) => r.model_id === "claude-opus-4-8");
    expect(opus?.source).toBe("anthropic");
    expect(opus?.input).toBe("6");
    expect(rows.some((r) => r.model_id === "no-price")).toBe(false);
    expect(rows.some((r) => r.model_id === "gpt-5.5")).toBe(true);
  });

  it("lists old and new prices only for changed existing models", () => {
    const diffs = diffPrices(builtin, modelsDevRows(modelsDev));
    expect(diffs).toEqual([
      {
        model_id: "claude-opus-4-8",
        display_name: "Claude Opus 4.8",
        source: "anthropic",
        changes: [{ field: "input", label: "Input", old: "5", new: "6" }],
      },
    ]);
  });

  it("renders a markdown table and never touches the built-in rows", () => {
    const before = JSON.stringify(builtin);
    const md = renderDiffMarkdown(
      diffPrices(builtin, modelsDevRows(modelsDev)),
    );
    expect(md).toContain("| Model | Source | Field | Old | New |");
    expect(md).toContain("| `claude-opus-4-8` | anthropic | Input | 5 | 6 |");
    expect(md).toContain("1 model(s) differ.");
    expect(JSON.stringify(builtin)).toBe(before);
  });
});
