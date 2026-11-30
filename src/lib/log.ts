/**
 * REF-19: the frontend logger. This is the only module allowed to touch
 * `console` (ESLint `no-console`). Errors are also forwarded to the backend
 * log through `log_frontend_error` (FIX-15), so they end up in the log file
 * users attach to bug reports.
 */
import { logFrontendError } from "@/lib/api/log";

export type LogLevel = "debug" | "info" | "warn" | "error";

const ORDER: Record<LogLevel, number> = {
  debug: 10,
  info: 20,
  warn: 30,
  error: 40,
};

let minLevel: LogLevel = import.meta.env?.DEV ? "debug" : "info";

/** Change the minimum level written to the console (errors always reach the backend). */
export function setLogLevel(level: LogLevel): void {
  minLevel = level;
}

function describe(value: unknown): string {
  if (value instanceof Error) {
    return value.stack ? `${value.message}\n${value.stack}` : value.message;
  }
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

function write(level: LogLevel, args: unknown[]): void {
  if (ORDER[level] < ORDER[minLevel]) return;
  console[level](...args);
}

export const logger = {
  debug: (...args: unknown[]): void => write("debug", args),
  info: (...args: unknown[]): void => write("info", args),
  warn: (...args: unknown[]): void => write("warn", args),
  /** Logs to the console and forwards the message to the backend log. */
  error: (...args: unknown[]): void => {
    write("error", args);
    logFrontendError(args.map(describe).join(" "), "frontend");
  },
};

/**
 * FIX-15: report an error with a context label to the console and the
 * backend log (best effort; never throws).
 */
export function reportError(error: unknown, context = "frontend"): void {
  write("error", [`[${context}]`, error]);
  logFrontendError(describe(error), context);
}
