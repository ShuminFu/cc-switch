import { http, HttpResponse } from "msw";

/**
 * CCS-1402: every IPC call in a test must hit an MSW handler. An unmocked
 * command answers with an error (so the product code sees a failed invoke
 * instead of a real network request) and fails the current test from
 * `assertNoUnmockedIpc`.
 */
const TAURI_ORIGIN = "http://tauri.local";

const unmocked: string[] = [];
const realRequests: string[] = [];

/** Must be registered after every specific handler. */
export const unmockedIpcHandler = http.all(
  `${TAURI_ORIGIN}/*`,
  ({ request }) => {
    const command = new URL(request.url).pathname.replace(/^\//, "");
    unmocked.push(command);
    return new HttpResponse(`unmocked IPC: ${command}`, { status: 500 });
  },
);

/**
 * `onUnhandledRequest` strategy: records every request no handler answered
 * and fails it. With the catch-all above these are requests to hosts other
 * than the IPC endpoint, which would otherwise go to the real network.
 */
export function rejectRealRequest(
  request: Request,
  print: { error: () => void },
) {
  realRequests.push(`${request.method} ${request.url}`);
  print.error();
}

export function takeUnmockedIpc(): string[] {
  return unmocked.splice(0);
}

export function takeRealRequests(): string[] {
  return realRequests.splice(0);
}

/** Throws (failing the test) when the test made unmocked or real requests. */
export function assertNoUnmockedIpc() {
  const commands = takeUnmockedIpc();
  const requests = takeRealRequests();
  const problems: string[] = [];
  if (commands.length > 0) {
    problems.push(
      `unmocked IPC: ${[...new Set(commands)].join(", ")} (add a handler in tests/msw/handlers.ts or server.use in the test)`,
    );
  }
  if (requests.length > 0) {
    problems.push(`real network requests: ${requests.join(", ")}`);
  }
  if (problems.length > 0) {
    throw new Error(problems.join("\n"));
  }
}
