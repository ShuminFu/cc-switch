/**
 * Environment variable conflict types, generated from
 * src-tauri/src/services/env_checker.rs and env_manager.rs (CCS-616).
 */
import type { EnvConflict as GeneratedEnvConflict } from "./generated/ipc";
import type { Refine } from "./refine";

export type { BackupInfo } from "./generated/ipc";

/** A conflicting variable; `sourceType` is "system" or "file". */
export type EnvConflict = Refine<
  GeneratedEnvConflict,
  { sourceType: "system" | "file" }
>;
