// CCS-1205 / CCS-1207: the command signatures generated from the Rust
// `#[tauri::command]` functions, and the duplicate-type-name guard.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  camelCase,
  duplicateTypeNames,
  OUTPUT,
  parseCommandFns,
  registeredCommands,
  renderCommands,
  renderFromRepo,
  typeModules,
} from "../../scripts/ipc-commands.mjs";

const root = path.resolve(__dirname, "../..");

const LIB_RS = `
fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            // providers
            commands::switch_provider,
            commands::get_settings,
            update_tray_menu,
        ]);
}`;

const COMMANDS_RS = `
#[tauri::command]
pub async fn switch_provider(
    state: State<'_, AppState>,
    app: AppType,
    #[allow(non_snake_case)] providerId: String,
    dry_run: Option<bool>,
) -> Result<SwitchResult, String> {
    todo!()
}

/// Doc comment with (parens) and "quotes".
#[tauri::command]
pub fn get_settings(app_handle: tauri::AppHandle) -> Result<crate::settings::AppSettings, String> {
    todo!()
}

#[tauri::command]
pub fn update_tray_menu<R: Runtime>(app: AppHandle<R>, items: Vec<(String, u32)>) -> bool {
    true
}
`;

const IPC_TS = `export type AppType = "claude" | "codex";
// Rust: AppSettings
export type Settings = { a: string };
export type SwitchResult = { ok: boolean };
`;

const render = (commandsRs = COMMANDS_RS) =>
  renderCommands({
    libRs: LIB_RS,
    sources: [{ file: "commands.rs", text: commandsRs }],
    ipcTs: IPC_TS,
  });

describe("generated command signatures (CCS-1205)", () => {
  it("reads the generate_handler! list", () => {
    expect(registeredCommands(LIB_RS)).toEqual([
      "switch_provider",
      "get_settings",
      "update_tray_menu",
    ]);
  });

  it("renames arguments like Tauri and drops injected parameters", () => {
    expect(camelCase("provider_id")).toBe("providerId");
    expect(camelCase("providerId")).toBe("providerId");
    const [fn] = parseCommandFns(COMMANDS_RS);
    expect(fn.params.map((p) => p.name)).toEqual([
      "app",
      "providerId",
      "dry_run",
    ]);
    expect(fn.ret).toBe("Result<SwitchResult, String>");
  });

  it("renders arguments, optionality and results with generated type names", () => {
    const out = render();
    expect(out).toContain(
      "  switch_provider: {\n    args: { app: AppType; providerId: string; dryRun?: boolean | null };\n    result: SwitchResult;\n  };",
    );
    expect(out).toContain(
      "  get_settings: {\n    args: void;\n    result: Settings;\n  };",
    );
    expect(out).toContain(
      "args: { items: Array<[string, number]> };\n    result: boolean;",
    );
    expect(out).toMatch(/import type \{\n {2}AppType,\n {2}Settings,/);
  });

  it("changes when a Rust argument is renamed", () => {
    const renamed = render(COMMANDS_RS.replace("dry_run:", "preview:"));
    expect(renamed).not.toBe(render());
    expect(renamed).toContain("preview?: boolean | null");
  });

  it("rejects a registered command without a #[tauri::command] fn", () => {
    expect(() =>
      renderCommands({
        libRs: LIB_RS,
        sources: [],
        ipcTs: IPC_TS,
      }),
    ).toThrow(/no #\[tauri::command\] fn named get_settings/);
  });

  it(`${OUTPUT} is up to date (pnpm gen:ipc-types)`, () => {
    expect(fs.readFileSync(path.join(root, OUTPUT), "utf8")).toBe(
      renderFromRepo(root),
    );
  });
});

describe("duplicate IPC type names (CCS-1207)", () => {
  const ipc =
    "export type Provider = { id: string };\nexport type Mode = 'a';\n";

  it("accepts types derived from the generated one", () => {
    expect(
      duplicateTypeNames(ipc, [
        {
          file: "a.ts",
          text: 'import type * as G from "./types/generated/ipc";\nexport type Provider = Refine<G.Provider, { id: "x" }>;\n',
        },
        {
          file: "b.ts",
          text: 'import type { Mode as GeneratedMode } from "./generated/ipc";\nexport type Mode = GeneratedMode;\n',
        },
      ]),
    ).toEqual([]);
  });

  it("rejects an independent declaration with a generated name", () => {
    expect(
      duplicateTypeNames(ipc, [
        {
          file: "a.ts",
          text: "export interface Provider {\n  id: string;\n}\n",
        },
        {
          file: "b.ts",
          text: 'import type * as G from "./generated/ipc";\nexport type Mode = "a" | "b";\n\nexport type Other = G.Mode;\n',
        },
      ]),
    ).toEqual(["a.ts: Provider", "b.ts: Mode"]);
  });

  it("finds none in src/types*", () => {
    const ipcTs = fs.readFileSync(
      path.join(root, "src/types/generated/ipc.ts"),
      "utf8",
    );
    expect(duplicateTypeNames(ipcTs, typeModules(root))).toEqual([]);
  });
});
