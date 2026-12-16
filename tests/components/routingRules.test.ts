import { describe, expect, it } from "vitest";
import {
  firstMatchingRule,
  globMatch,
  moveItem,
  ruleLabel,
  toggleRuleProvider,
} from "@/components/proxy/routingRules";

const rule = (pattern: string, name = "") => ({
  name,
  pattern,
  providers: [],
  strategy: null,
  exclusive: false,
});

describe("routing rule preview (CCS-097)", () => {
  // Same cases as routing.rs glob_matches_star_patterns_case_insensitively.
  it("matches like the proxy's *-only, case-insensitive glob", () => {
    expect(globMatch("claude-haiku-*", "claude-haiku-4-5")).toBe(true);
    expect(globMatch("*opus*", "claude-opus-4-8")).toBe(true);
    expect(globMatch("gpt-5", "gpt-5")).toBe(true);
    expect(globMatch("gpt-5", "gpt-5-mini")).toBe(false);
    expect(globMatch("*", "")).toBe(true);
    expect(globMatch("a*b", "acd")).toBe(false);
    expect(globMatch("Claude-Haiku-*", "claude-HAIKU-4")).toBe(true);
    // `?` and classes are literal, as in the proxy.
    expect(globMatch("gpt-?", "gpt-5")).toBe(false);
  });

  it("picks the first matching rule and labels it like the trace", () => {
    const rules = [rule("*opus*", "big"), rule("claude-*")];
    expect(firstMatchingRule(rules, "claude-opus-4")).toBe(0);
    expect(firstMatchingRule(rules, "claude-haiku-4")).toBe(1);
    expect(firstMatchingRule(rules, "gpt-5")).toBe(-1);
    expect(ruleLabel(rules[0])).toBe("big");
    expect(ruleLabel(rules[1])).toBe("claude-*");
  });

  it("reorders without dropping items", () => {
    expect(moveItem(["a", "b", "c"], 2, -1)).toEqual(["a", "c", "b"]);
    expect(moveItem(["a", "b"], 0, -1)).toEqual(["a", "b"]);
  });
});

describe("toggleRuleProvider (review B28)", () => {
  const queueIds = ["a", "b", "c"];

  it("keeps queued providers in queue order whatever the click order", () => {
    let selected = toggleRuleProvider([], queueIds, "c", true);
    selected = toggleRuleProvider(selected, queueIds, "a", true);
    expect(selected).toEqual(["a", "c"]);
    selected = toggleRuleProvider(selected, queueIds, "a", false);
    selected = toggleRuleProvider(selected, queueIds, "a", true);
    expect(selected).toEqual(["a", "c"]);
  });

  it("keeps ids that left the queue after the queued ones until removed", () => {
    const selected = toggleRuleProvider(["gone", "b"], queueIds, "a", true);
    expect(selected).toEqual(["a", "b", "gone"]);
    expect(toggleRuleProvider(selected, queueIds, "gone", false)).toEqual([
      "a",
      "b",
    ]);
  });
});
