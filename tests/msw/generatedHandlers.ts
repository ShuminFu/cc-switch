import { http, HttpResponse } from "msw";
import {
  COMMAND_NAMES,
  type CommandName,
} from "@/types/generated/commandNames";

/**
 * QA-06: MSW handlers derived from the generated command list
 * (`src/types/generated/commandNames.ts`, written by `cargo test`).
 *
 * Every registered command gets a fallback that answers `null`, so a test
 * that triggers an un-mocked command gets a deterministic response instead of
 * a network error. Hand-written handlers in `handlers.ts` come first and win.
 */
export const TAURI_ENDPOINT = "http://tauri.local";

export const commandUrl = (name: CommandName) => `${TAURI_ENDPOINT}/${name}`;

export const fallbackHandlers = COMMAND_NAMES.map((name) =>
  http.post(commandUrl(name), () => HttpResponse.json(null)),
);

/** Command names a list of MSW handlers mocks (for drift checks). */
export const mockedCommandNames = (
  list: ReadonlyArray<{ info: { path: unknown } }>,
): string[] =>
  list
    .map((h) => String(h.info.path))
    .filter((p) => p.startsWith(`${TAURI_ENDPOINT}/`))
    .map((p) => p.slice(TAURI_ENDPOINT.length + 1));
