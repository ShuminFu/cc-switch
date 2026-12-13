import { http, HttpResponse } from "msw";
import { server } from "./server";

export const TAURI_ENDPOINT = "http://tauri.local";

/**
 * Commands invoked during the current test that had no MSW handler. The
 * global afterEach in setupTests.ts fails the test if this is non-empty, so a
 * missing mock is reported by name instead of silently turning into a
 * generic network error that the test then asserts on by accident.
 */
const unhandled: string[] = [];

export const unhandledInvokeMessage = (command: string) =>
  `Unhandled Tauri command "${command}": add a handler in tests/msw/handlers.ts or use server.use()/mockInvokeError() in the test`;

/**
 * Catch-all registered after every default handler. Per-test handlers added
 * with server.use() take precedence because MSW prepends them.
 */
export const unhandledInvokeHandler = http.post(
  `${TAURI_ENDPOINT}/:command`,
  ({ params }) => {
    const command = String(params.command);
    unhandled.push(command);
    return HttpResponse.text(unhandledInvokeMessage(command), { status: 500 });
  },
);

/** Returns and clears the commands that reached the catch-all. */
export const takeUnhandledInvokes = (): string[] =>
  unhandled.splice(0, unhandled.length);

/**
 * For tests that deliberately exercise a failing command: the invoke rejects
 * with `message` (the serialized error string, like production Tauri).
 */
export const mockInvokeError = (command: string, message = "mock error") => {
  server.use(
    http.post(`${TAURI_ENDPOINT}/${command}`, () =>
      HttpResponse.text(message, { status: 500 }),
    ),
  );
};
