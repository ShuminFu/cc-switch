#!/usr/bin/env node
/**
 * Maintainer tool for the signed remote preset feed (FEAT-05).
 *
 *   keygen  --out <private-key.pem>
 *       Create an ed25519 key pair. The private key is written (mode 600) to
 *       --out and must never be committed; the printed public key goes into
 *       PRESET_FEED_PUBLIC_KEY in src-tauri/src/services/preset_feed.rs.
 *
 *   payload --out <payload.json>
 *       Start a payload from the bundled data: the vendor registry
 *       (src/config/vendors/registry.json), the balance adapters
 *       (src-tauri/src/services/balance_adapters.json) and the coding-plan
 *       quota adapters (src-tauri/src/services/quota_adapters/coding_plan.json).
 *       Builds released before FEAT-15 reject a feed with `codingPlanAdapters`
 *       (unknown field), so sign it with a --min-app-version of the first
 *       release that has it, or drop the section. Add `presets`
 *       ({ "<app>": [ { "name": ..., ... } ] }) and `pricing`
 *       ({ "models": [...], "repairs": [...] }) by hand as needed.
 *
 *   sign    --payload <payload.json> --version <n> --min-app-version <x.y.z> --out <feed.json>
 *       Sign a payload. The private key is read from CC_SWITCH_PRESET_FEED_KEY
 *       (PEM text) or from the file named by CC_SWITCH_PRESET_FEED_KEY_FILE.
 *       `version` must increase with every published feed: the app ignores a
 *       feed older than the one it has cached.
 *
 *   verify  --feed <feed.json> --public-key <base64>
 *       Check a signed feed against a public key.
 *
 * The signed message is
 *   "cc-switch-preset-feed/v1\n" + version + "\n" + min_app_version + "\n" + payload
 * where `payload` is the exact JSON string stored in the envelope.
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DOMAIN = "cc-switch-preset-feed/v1";
const SCHEMA = 1;

function args(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i += 2) {
    if (!argv[i].startsWith("--")) throw new Error(`unexpected ${argv[i]}`);
    out[argv[i].slice(2)] = argv[i + 1];
  }
  return out;
}

function need(opts, key) {
  if (opts[key] === undefined) throw new Error(`missing --${key}`);
  return opts[key];
}

const message = (version, minAppVersion, payload) =>
  Buffer.from(`${DOMAIN}\n${version}\n${minAppVersion}\n${payload}`, "utf8");

function rawPublicKey(keyObject) {
  // SPKI DER for ed25519 is a fixed 12-byte prefix + the 32-byte key.
  const der = keyObject.export({ format: "der", type: "spki" });
  return der.subarray(der.length - 32).toString("base64");
}

function publicKeyFromRaw(b64) {
  const raw = Buffer.from(b64, "base64");
  if (raw.length !== 32) throw new Error("public key must be 32 bytes");
  const prefix = Buffer.from("302a300506032b6570032100", "hex");
  return crypto.createPublicKey({
    key: Buffer.concat([prefix, raw]),
    format: "der",
    type: "spki",
  });
}

function loadPrivateKey() {
  const pem =
    process.env.CC_SWITCH_PRESET_FEED_KEY ??
    (process.env.CC_SWITCH_PRESET_FEED_KEY_FILE
      ? fs.readFileSync(process.env.CC_SWITCH_PRESET_FEED_KEY_FILE, "utf8")
      : undefined);
  if (!pem) {
    throw new Error(
      "set CC_SWITCH_PRESET_FEED_KEY or CC_SWITCH_PRESET_FEED_KEY_FILE",
    );
  }
  return crypto.createPrivateKey(pem);
}

const [command, ...rest] = process.argv.slice(2);
const opts = args(rest);

switch (command) {
  case "keygen": {
    const out = need(opts, "out");
    const { privateKey, publicKey } = crypto.generateKeyPairSync("ed25519");
    fs.writeFileSync(
      out,
      privateKey.export({ format: "pem", type: "pkcs8" }),
      { mode: 0o600, flag: "wx" },
    );
    console.log(`private key written to ${out} (keep it secret)`);
    console.log(`PRESET_FEED_PUBLIC_KEY = "${rawPublicKey(publicKey)}"`);
    break;
  }
  case "payload": {
    const read = (p) => JSON.parse(fs.readFileSync(path.join(ROOT, p), "utf8"));
    const payload = {
      schema: SCHEMA,
      vendors: read("src/config/vendors/registry.json"),
      presets: {},
      balanceAdapters: read("src-tauri/src/services/balance_adapters.json"),
      codingPlanAdapters: read("src-tauri/src/services/quota_adapters/coding_plan.json"),
    };
    fs.writeFileSync(need(opts, "out"), JSON.stringify(payload, null, 2) + "\n");
    break;
  }
  case "sign": {
    const version = Number(need(opts, "version"));
    if (!Number.isInteger(version) || version < 1) {
      throw new Error("--version must be a positive integer");
    }
    const minAppVersion = need(opts, "min-app-version");
    if (!/^\d+\.\d+\.\d+$/.test(minAppVersion)) {
      throw new Error("--min-app-version must look like 3.17.0");
    }
    const parsed = JSON.parse(fs.readFileSync(need(opts, "payload"), "utf8"));
    if (parsed.schema !== SCHEMA) throw new Error(`payload.schema must be ${SCHEMA}`);
    const payload = JSON.stringify(parsed);
    const signature = crypto
      .sign(null, message(version, minAppVersion, payload), loadPrivateKey())
      .toString("base64");
    const feed = { version, min_app_version: minAppVersion, payload, signature };
    fs.writeFileSync(need(opts, "out"), JSON.stringify(feed, null, 2) + "\n");
    console.log(`signed feed v${version} written to ${opts.out}`);
    break;
  }
  case "verify": {
    const feed = JSON.parse(fs.readFileSync(need(opts, "feed"), "utf8"));
    const ok = crypto.verify(
      null,
      message(feed.version, feed.min_app_version, feed.payload),
      publicKeyFromRaw(need(opts, "public-key")),
      Buffer.from(feed.signature, "base64"),
    );
    console.log(ok ? "signature OK" : "signature INVALID");
    process.exit(ok ? 0 : 1);
    break;
  }
  default:
    console.error(
      "usage: sign-preset-feed.mjs keygen|payload|sign|verify [--options]",
    );
    process.exit(2);
}
