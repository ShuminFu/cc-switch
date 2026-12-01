#!/usr/bin/env node
// CCS-616: TypeScript types for the IPC surface, generated from the Rust
// serde types (src-tauri/src/ipc_types.rs) into src/types/generated/ipc.ts.
// CCS-1205: plus the command signatures (scripts/ipc-commands.mjs) in
// src/types/generated/commands.ts.
//
//   node scripts/ipc-types.mjs           regenerate both (pnpm gen:ipc-types)
//   node scripts/ipc-types.mjs --check   fail when either is stale or the
//                                        command map in src/lib/api/commands
//                                        no longer matches the Rust commands
//                                        (pnpm check:ipc-types)
//
// ipc.ts comes from the `ipc_types` cargo test: it renders the types and
// either writes them (CC_SWITCH_UPDATE_IPC_TYPES=1) or compares them with
// the checked-in file. Plain `cargo test` runs the same comparison.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  duplicateTypeNames,
  OUTPUT as COMMANDS_OUTPUT,
  renderFromRepo,
  typeModules,
} from "./ipc-commands.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const check = process.argv.includes("--check");

// tauri's build script needs the frontend dist directory to exist.
fs.mkdirSync(path.join(root, "dist"), { recursive: true });

const env = { ...process.env };
if (check) delete env.CC_SWITCH_UPDATE_IPC_TYPES;
else env.CC_SWITCH_UPDATE_IPC_TYPES = "1";

const result = spawnSync(
  "cargo",
  ["test", "--manifest-path", "src-tauri/Cargo.toml", "--lib", "ipc_types::"],
  { cwd: root, env, stdio: "inherit" },
);
if (result.error) {
  console.error(result.error.message);
  process.exit(1);
}
if (result.status !== 0) {
  if (check) {
    console.error(
      "\nsrc/types/generated/ipc.ts is out of date: run `pnpm gen:ipc-types` and commit it.",
    );
  }
  process.exit(result.status ?? 1);
}

const commandsPath = path.join(root, COMMANDS_OUTPUT);
const commands = renderFromRepo(root);
if (!check) {
  fs.writeFileSync(commandsPath, commands);
  console.log(`Wrote src/types/generated/ipc.ts and ${COMMANDS_OUTPUT}.`);
  process.exit(0);
}

const current = fs.existsSync(commandsPath)
  ? fs.readFileSync(commandsPath, "utf8").replace(/\r\n/g, "\n")
  : "";
if (current !== commands) {
  console.error(
    `\n${COMMANDS_OUTPUT} is out of date with the Rust commands: run \`pnpm gen:ipc-types\` and commit it.`,
  );
  process.exit(1);
}

// CCS-1207: a hand-written type must not shadow a generated one.
const duplicates = duplicateTypeNames(
  fs.readFileSync(path.join(root, "src/types/generated/ipc.ts"), "utf8"),
  typeModules(root),
);
if (duplicates.length) {
  console.error(
    "\nThese src/types* types share a name with a generated IPC type but are not derived from it " +
      "(use G.Name or Refine<GeneratedName, ...>, or rename them):\n  " +
      duplicates.join("\n  "),
  );
  process.exit(1);
}

// The hand-written command map against the generated signatures
// (COMMANDS_MATCH_RUST in src/lib/api/commands/index.ts).
const tsc = spawnSync(
  process.execPath,
  [
    createRequire(import.meta.url).resolve("typescript/bin/tsc"),
    "-p",
    "tsconfig.ipc.json",
  ],
  { cwd: root, stdio: "inherit" },
);
if (tsc.status !== 0) {
  console.error(
    "\nsrc/lib/api/commands does not match the Rust command signatures (see the errors above).",
  );
  process.exit(tsc.status ?? 1);
}
console.log(
  "src/types/generated/{ipc,commands}.ts and the command map match the Rust IPC surface.",
);
