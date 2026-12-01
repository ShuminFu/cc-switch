#!/usr/bin/env node
// CCS-616: TypeScript types for the IPC surface, generated from the Rust
// serde types (src-tauri/src/ipc_types.rs) into src/types/generated/ipc.ts.
//
//   node scripts/ipc-types.mjs           regenerate the file (pnpm gen:ipc-types)
//   node scripts/ipc-types.mjs --check   fail when it is stale (pnpm check:ipc-types)
//
// Both run the `ipc_types` cargo test: it renders the types and either
// writes them (CC_SWITCH_UPDATE_IPC_TYPES=1) or compares them with the
// checked-in file. Plain `cargo test` runs the same comparison.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const check = process.argv.includes("--check");

// tauri's build script needs the frontend dist directory to exist.
fs.mkdirSync(path.join(root, "dist"), { recursive: true });

const env = { ...process.env };
if (check) delete env.CC_SWITCH_UPDATE_IPC_TYPES;
else env.CC_SWITCH_UPDATE_IPC_TYPES = "1";

const result = spawnSync(
  "cargo",
  [
    "test",
    "--manifest-path",
    "src-tauri/Cargo.toml",
    "--lib",
    "ipc_types::",
  ],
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
console.log(
  check
    ? "src/types/generated/ipc.ts matches the Rust IPC types."
    : "Wrote src/types/generated/ipc.ts.",
);
