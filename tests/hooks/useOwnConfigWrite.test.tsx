import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useOwnConfigWrite } from "@/components/providers/forms/hooks/useOwnConfigWrite";
import { useCodexConfigState } from "@/components/providers/forms/hooks/useCodexConfigState";

describe("useOwnConfigWrite (CCS-213)", () => {
  it("skips while the parent still passes the pre-write config", () => {
    const { result } = renderHook(() => useOwnConfigWrite());
    result.current.markOwnWrite("old", "new");
    expect(result.current.isOwnWrite("old")).toBe(true);
    expect(result.current.isOwnWrite("old")).toBe(true);
    // our write landed: skip once, then stop tracking
    expect(result.current.isOwnWrite("new")).toBe(true);
    expect(result.current.isOwnWrite("new")).toBe(false);
  });

  it("treats any other config as an external change", () => {
    const { result } = renderHook(() => useOwnConfigWrite());
    result.current.markOwnWrite("old", "new");
    expect(result.current.isOwnWrite("external")).toBe(false);
    expect(result.current.isOwnWrite("old")).toBe(false);
  });

  it("does not track no-op writes", () => {
    const { result } = renderHook(() => useOwnConfigWrite());
    result.current.markOwnWrite("same", "same");
    expect(result.current.isOwnWrite("same")).toBe(false);
  });

  it("keeps stable callbacks across renders", () => {
    const { result, rerender } = renderHook(() => useOwnConfigWrite());
    const first = result.current;
    rerender();
    expect(result.current.markOwnWrite).toBe(first.markOwnWrite);
    expect(result.current.isOwnWrite).toBe(first.isOwnWrite);
  });
});

const CONFIG = `model_provider = "custom"
model = "m1"

[model_providers.custom]
name = "custom"
base_url = "https://a.example/v1"
wire_api = "responses"
`;

describe("useCodexConfigState sync without timers (CCS-213)", () => {
  // Stable initialData: the hook re-initialises whenever it changes.
  const initialData = { settingsConfig: { auth: {}, config: CONFIG } };
  function setup() {
    return renderHook(() => useCodexConfigState({ initialData }));
  }

  it("typing a base URL writes it to the TOML and keeps the input", () => {
    const { result } = setup();
    expect(result.current.codexBaseUrl).toBe("https://a.example/v1");

    act(() => {
      result.current.handleCodexBaseUrlChange("https://b.example/v1 ");
    });

    expect(result.current.codexBaseUrl).toBe("https://b.example/v1");
    expect(result.current.codexConfig).toContain(
      'base_url = "https://b.example/v1"',
    );
  });

  it("typing a model writes it to the TOML and keeps the input", () => {
    const { result } = setup();
    act(() => {
      result.current.handleCodexModelChange("m2");
    });
    expect(result.current.codexModel).toBe("m2");
    expect(result.current.codexConfig).toContain('model = "m2"');
  });

  it("editing the TOML directly updates base URL and model", () => {
    const { result } = setup();
    act(() => {
      result.current.handleCodexConfigChange(
        CONFIG.replace("https://a.example/v1", "https://c.example/v1").replace(
          'model = "m1"',
          'model = "m3"',
        ),
      );
    });
    expect(result.current.codexBaseUrl).toBe("https://c.example/v1");
    expect(result.current.codexModel).toBe("m3");
  });
});
