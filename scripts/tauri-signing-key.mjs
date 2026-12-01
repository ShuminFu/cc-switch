#!/usr/bin/env node
// Runs one command with the Tauri updater signing key (CCS-918, CCS-919).
//
//   node scripts/tauri-signing-key.mjs exec -- pnpm tauri build ...
//
// Reads TAURI_SIGNING_PRIVATE_KEY (and the optional
// TAURI_SIGNING_PRIVATE_KEY_PASSWORD) from the step's `env:`, accepts the key
// in any of the formats the repository secret has been stored in, masks the
// normalized value in the log, and passes it to the command only:
//
// - TAURI_SIGNING_PRIVATE_KEY / _PASSWORD for `tauri build` (bundler);
// - TAURI_PRIVATE_KEY / TAURI_PRIVATE_KEY_PASSWORD for `tauri signer sign`
//   of the lockfile-pinned CLI, which reads those names.
//
// The key never goes to $GITHUB_ENV, a file or the command line, so later
// steps (third-party actions included) cannot read it.
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const COMMENT = "untrusted comment:";

/**
 * Normalizes a minisign secret key as `tauri signer generate` writes it:
 * base64 of the two-line key file. Accepts the two-line file itself, its
 * base64, or the bare base64 key line.
 */
export function normalizeSigningKey(raw) {
  const text = String(raw ?? "")
    .replace(/\r/g, "")
    .trim();
  if (!text) throw new Error("TAURI_SIGNING_PRIVATE_KEY is empty");
  const toB64 = (twoLines) =>
    Buffer.from(`${twoLines.trim()}\n`, "utf8").toString("base64");
  if (text.startsWith(COMMENT)) return toB64(text);
  if (/^[A-Za-z0-9+/=\s]+$/.test(text)) {
    const compact = text.replace(/\s+/g, "");
    const decoded = Buffer.from(compact, "base64").toString("utf8");
    if (decoded.startsWith(COMMENT)) return toB64(decoded);
    // The bare second line of the key file.
    return toB64(`${COMMENT} tauri signing key\n${compact}`);
  }
  // Never echo any part of the key.
  throw new Error(
    "TAURI_SIGNING_PRIVATE_KEY is neither the key file, its base64, nor the base64 key line",
  );
}

/** Environment for the signed command. */
export function signingEnv(env) {
  const key = normalizeSigningKey(env.TAURI_SIGNING_PRIVATE_KEY);
  const password = env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "";
  return {
    key,
    env: {
      ...env,
      TAURI_SIGNING_PRIVATE_KEY: key,
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password,
      TAURI_PRIVATE_KEY: key,
      TAURI_PRIVATE_KEY_PASSWORD: password,
    },
  };
}

function main() {
  const argv = process.argv.slice(2);
  const sep = argv.indexOf("--");
  if (argv[0] !== "exec" || sep < 0 || sep === argv.length - 1) {
    throw new Error("usage: tauri-signing-key.mjs exec -- <command> [args...]");
  }
  const { key, env } = signingEnv(process.env);
  // Workflow command: hide the normalized key in every later log line.
  if (process.env.GITHUB_ACTIONS) console.log(`::add-mask::${key}`);
  const [cmd, ...args] = argv.slice(sep + 1);
  const r = spawnSync(cmd, args, {
    stdio: "inherit",
    env,
    // pnpm is a .cmd shim on Windows.
    shell: process.platform === "win32",
  });
  if (r.error) throw r.error;
  process.exit(r.status ?? 1);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
