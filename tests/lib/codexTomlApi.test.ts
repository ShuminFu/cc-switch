import { describe, it, expect, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...a: unknown[]) => invokeMock(...a),
}));

// REF-17: the TOML editing itself is tested in Rust
// (`codex_config::form_fields`); this only covers the API wiring.
describe("REF-17 codexTomlApi", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    // The global setup already loaded the API module with its own invoke mock.
    vi.resetModules();
  });

  it("inspects config text through the backend", async () => {
    const { codexTomlApi } = await import("@/lib/api/codexToml");
    invokeMock.mockResolvedValue({
      wireApi: "chat",
      baseUrl: "https://relay.example/v1",
      goalMode: false,
      remoteCompaction: false,
    });

    const fields = await codexTomlApi.inspect('wire_api = "chat"');

    expect(invokeMock).toHaveBeenCalledWith("codex_toml_inspect", {
      configText: 'wire_api = "chat"',
    });
    expect(fields.wireApi).toBe("chat");
  });

  it("sends a batch of edits and returns the new text", async () => {
    const { codexTomlApi } = await import("@/lib/api/codexToml");
    invokeMock.mockResolvedValue('base_url = "https://new.example/v1"\n');

    const out = await codexTomlApi.edit("", [
      { op: "setBaseUrl", value: "https://new.example/v1" },
      { op: "setTopLevelInt", field: "model_context_window", value: 128000 },
    ]);

    expect(invokeMock).toHaveBeenCalledWith("codex_toml_edit", {
      configText: "",
      edits: [
        { op: "setBaseUrl", value: "https://new.example/v1" },
        {
          op: "setTopLevelInt",
          field: "model_context_window",
          value: 128000,
        },
      ],
    });
    expect(out).toBe('base_url = "https://new.example/v1"\n');
  });
});
