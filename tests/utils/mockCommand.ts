import { http, HttpResponse } from "msw";
import { server } from "../msw/server";

const TAURI_ENDPOINT = "http://tauri.local";

type Args = Record<string, unknown>;

/**
 * Answer a Tauri command in this test (on top of the generated `null`
 * fallbacks). The resolver gets the invoke args; returning an `Error`
 * rejects the invoke with its message. Returns the list of received args.
 */
export function mockCommand(
  command: string,
  resolver: (args: Args) => unknown,
): Args[];
export function mockCommand(command: string, value: unknown): Args[];
export function mockCommand(command: string, resolver: unknown): Args[] {
  const calls: Args[] = [];
  server.use(
    http.post(`${TAURI_ENDPOINT}/${command}`, async ({ request }) => {
      const args = ((await request.json()) ?? {}) as Args;
      calls.push(args);
      const value =
        typeof resolver === "function"
          ? (resolver as (a: Args) => unknown)(args)
          : resolver;
      if (value instanceof Error) {
        return new HttpResponse(value.message, { status: 500 });
      }
      return HttpResponse.json(value ?? null);
    }),
  );
  return calls;
}
