/**
 * Client for the CC Switch local API (PL-02): newline-delimited JSON-RPC
 * 2.0 over a Unix socket or Windows named pipe; `auth` must come first.
 * The token is used for that one message and never stored or logged.
 */
import * as net from "node:net";

export class ApiError extends Error {
  constructor(
    message: string,
    /** JSON-RPC error code (-32001 unauthorized, -32601 unknown method, -32000 app error). */
    readonly rpcCode: number,
    /** `AppError` code for app errors (`data.code`). */
    readonly appCode?: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

interface RpcResponse {
  id?: unknown;
  result?: unknown;
  error?: { code: number; message: string; data?: { code?: string } };
}

export interface CallOptions {
  timeoutMs?: number;
}

/**
 * One connection: authenticates, runs `calls` in order and closes.
 * Short-lived connections keep the extension stateless.
 */
export async function withConnection<T>(
  endpoint: string,
  token: string,
  run: (call: (method: string, params?: object) => Promise<unknown>) => Promise<T>,
  { timeoutMs = 5000 }: CallOptions = {},
): Promise<T> {
  const socket = net.createConnection(endpoint);
  socket.setEncoding("utf8");
  let buffer = "";
  let nextId = 1;
  const pending = new Map<
    number,
    { resolve: (v: unknown) => void; reject: (e: Error) => void }
  >();
  let failure: Error | null = null;

  const failAll = (e: Error) => {
    failure = failure ?? e;
    for (const p of pending.values()) p.reject(failure);
    pending.clear();
  };

  socket.on("data", (chunk: string) => {
    buffer += chunk;
    let nl: number;
    while ((nl = buffer.indexOf("\n")) >= 0) {
      const line = buffer.slice(0, nl).trim();
      buffer = buffer.slice(nl + 1);
      if (!line) continue;
      let msg: RpcResponse;
      try {
        msg = JSON.parse(line) as RpcResponse;
      } catch {
        failAll(new ApiError("invalid response from CC Switch", -32700));
        return;
      }
      const id = typeof msg.id === "number" ? msg.id : -1;
      const waiter = pending.get(id);
      if (!waiter) continue;
      pending.delete(id);
      if (msg.error) {
        waiter.reject(
          new ApiError(msg.error.message, msg.error.code, msg.error.data?.code),
        );
      } else {
        waiter.resolve(msg.result);
      }
    }
  });
  socket.on("error", (e) => failAll(e));
  socket.on("close", () => failAll(new Error("connection closed")));

  const connected = new Promise<void>((resolve, reject) => {
    socket.once("connect", () => resolve());
    socket.once("error", reject);
  });

  const call = (method: string, params: object = {}) => {
    if (failure) return Promise.reject(failure);
    const id = nextId++;
    return new Promise<unknown>((resolve, reject) => {
      pending.set(id, { resolve, reject });
      socket.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  };

  let timer: NodeJS.Timeout | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(
      () => reject(new Error(`CC Switch did not answer within ${timeoutMs} ms`)),
      timeoutMs,
    );
  });

  try {
    return await Promise.race([
      (async () => {
        await connected;
        await call("auth", { token });
        return run(call);
      })(),
      timeout,
    ]);
  } finally {
    if (timer) clearTimeout(timer);
    socket.destroy();
  }
}
