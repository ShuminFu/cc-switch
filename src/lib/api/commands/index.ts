/**
 * Typed Tauri command map (CCS-214, split by domain in CCS-1205).
 *
 * Every command registered in `generate_handler!` (src-tauri/src/lib.rs) is
 * listed in one of the per-domain maps next to this file, with its argument
 * object and result type; `typedInvoke` is the only way src/lib/api calls
 * the backend. Commands without arguments use `args: void`.
 *
 * The maps are checked against src/types/generated/commands.ts, which
 * `pnpm gen:ipc-types` generates from the Rust command signatures: a
 * command missing on either side, an argument name that differs from the
 * Rust parameter, or an argument or result type the Rust side cannot
 * produce fails `pnpm typecheck` and `pnpm check:ipc-types`.
 *
 * Adding a command: add it to the Rust domain module and generate_handler!,
 * run `pnpm gen:ipc-types`, then add the entry (alphabetically) to the
 * matching domain file here.
 */
import { invoke } from "@tauri-apps/api/core";
import { recordIpcCall } from "@/lib/diagnostics";
import type { GeneratedCommands } from "@/types/generated/commands";
import type { AppsCommands } from "./apps";
import type { AuthCommands } from "./auth";
import type { BundlesCommands } from "./bundles";
import type { McpCommands } from "./mcp";
import type { PromptsCommands } from "./prompts";
import type { ProvidersCommands } from "./providers";
import type { ProxyCommands } from "./proxy";
import type { RoutingCommands } from "./routing";
import type { SessionsCommands } from "./sessions";
import type { SettingsCommands } from "./settings";
import type { SkillsCommands } from "./skills";
import type { SyncCommands } from "./sync";
import type { UsageCommands } from "./usage";

export type { SecretStorageBackend } from "./settings";

/** Provider API key storage state and keychain migration result (CCS-304). */
export type {
  ProviderKeyMigration,
  ProviderKeyStorageStatus,
} from "@/types/generated/ipc";

/** Every command; a name defined in two domains fails to compile. */
export interface Commands
  extends AppsCommands,
    AuthCommands,
    BundlesCommands,
    McpCommands,
    PromptsCommands,
    ProvidersCommands,
    ProxyCommands,
    RoutingCommands,
    SessionsCommands,
    SettingsCommands,
    SkillsCommands,
    SyncCommands,
    UsageCommands {}

export type CommandName = keyof Commands;
export type CommandArgs<K extends CommandName> = Commands[K]["args"];
export type CommandResult<K extends CommandName> = Commands[K]["result"];

type Equals<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2
    ? true
    : false;
type ArgObject<A> = [A] extends [void] ? Record<never, never> : A;

/**
 * The generated shapes describe what Rust serializes, so a `#[serde(default)]`
 * field is required there although a command accepts it missing: nested
 * fields are compared as optional, only their types have to fit.
 */
type Loose<T> = T extends readonly (infer U)[]
  ? Loose<U>[]
  : T extends object
    ? { [P in keyof T]?: Loose<T[P]> }
    : T;
type RequiredKeys<T> = {
  [P in keyof T]-?: Record<never, never> extends Pick<T, P> ? never : P;
}[keyof T];

type ArgProblem<K extends string, Mine, Rust> =
  Equals<keyof ArgObject<Mine>, keyof ArgObject<Rust>> extends false
    ? `${K}: argument names differ from the Rust command`
    : [
          Exclude<RequiredKeys<ArgObject<Rust>>, RequiredKeys<ArgObject<Mine>>>,
        ] extends [never]
      ? ArgObject<Mine> extends {
          [P in keyof ArgObject<Rust>]?: Loose<ArgObject<Rust>[P]>;
        }
        ? never
        : `${K}: argument types differ from the Rust command`
      : `${K}: a required argument is optional in the command map`;

type ResultProblem<K extends string, Mine, Rust> = [Mine] extends [Loose<Rust>]
  ? never
  : `${K}: result type differs from the Rust command`;

/**
 * Every difference between {@link Commands} and the generated Rust
 * signatures. An argument may be narrower than the Rust type (`AppId` for a
 * `String`); a result may be narrower too, but not `unknown` where Rust has
 * a type.
 */
export type CommandMismatch = {
  [K in CommandName | keyof GeneratedCommands]: K extends CommandName
    ? K extends keyof GeneratedCommands
      ?
          | ArgProblem<K, Commands[K]["args"], GeneratedCommands[K]["args"]>
          | ResultProblem<
              K,
              Commands[K]["result"],
              GeneratedCommands[K]["result"]
            >
      : `${K}: not registered in generate_handler!`
    : `${K}: missing from the command map`;
}[CommandName | keyof GeneratedCommands];

/** Fails to compile, naming the commands, while {@link CommandMismatch} is not empty. */
export const COMMANDS_MATCH_RUST: [CommandMismatch] extends [never]
  ? true
  : CommandMismatch = true;

/** Type-checked wrapper around Tauri's `invoke`. */
export function typedInvoke<K extends CommandName>(
  command: K,
  ...args: CommandArgs<K> extends void ? [] : [CommandArgs<K>]
): Promise<CommandResult<K>> {
  const started = performance.now();
  // Only the command name and outcome are recorded (crash diagnostics, CCS-526).
  return invoke<CommandResult<K>>(
    command,
    args[0] as Record<string, unknown> | undefined,
  ).then(
    (result) => {
      recordIpcCall(command, true, performance.now() - started);
      return result;
    },
    (error: unknown) => {
      recordIpcCall(command, false, performance.now() - started);
      throw error;
    },
  );
}
