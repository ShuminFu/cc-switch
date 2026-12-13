import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useCodexConfigState } from "@/components/providers/forms/hooks/useCodexConfigState";

// CCS-074: typographic quotes inside TOML string values must survive typing
// in the Codex config editor; only curly delimiters that break parsing are fixed.
describe("useCodexConfigState curly quote handling", () => {
  const typeConfig = (value: string) => {
    const { result } = renderHook(() => useCodexConfigState({}));
    act(() => {
      result.current.handleCodexConfigChange(value);
    });
    return result.current.codexConfig;
  };

  it("keeps curly quotes inside a basic string byte-identical", () => {
    expect(typeConfig('x = "a “b” c"')).toBe('x = "a “b” c"');
  });

  it("keeps a typographic apostrophe inside a literal string", () => {
    expect(typeConfig("note = 'it’s'")).toBe("note = 'it’s'");
  });

  it("still repairs curly quotes used as delimiters", () => {
    expect(typeConfig("model = “gpt-5”")).toBe('model = "gpt-5"');
  });
});
