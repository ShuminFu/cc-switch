/**
 * CA-01 / CA-02: verify `tauri signer` signatures (minisign format) in Node,
 * the same way the app does (`minisign-verify` in services/catalog.rs and the
 * updater plugin). Used by `scripts/verify-release.mjs` to check updater
 * artifacts and `catalog.json` before they are published.
 *
 * Formats (all text, usually wrapped once more in base64 by `tauri signer`):
 *   public key: "untrusted comment: …\n" + b64("Ed" + keyId[8] + pk[32])
 *   signature:  "untrusted comment: …\n" + b64(alg[2] + keyId[8] + sig[64])
 *               + "\ntrusted comment: …\n" + b64(globalSig[64])
 * alg "ED" signs BLAKE2b-512(data) (what tauri signer produces), "Ed" signs
 * the raw data. The global signature covers sig[64] + trusted comment.
 *
 * `generateKeyPair` / `sign` exist for tests (throwaway keys) only.
 */
import crypto from "node:crypto";

const B64_LINE = /^[A-Za-z0-9+/=\s]+$/;

/** Accept the text form or the extra base64 wrapping `tauri signer` uses. */
export function unwrap(text) {
  const t = String(text).trim();
  if (t.startsWith("untrusted comment:")) return t;
  if (B64_LINE.test(t)) {
    const decoded = Buffer.from(t, "base64").toString("utf8");
    if (decoded.startsWith("untrusted comment:")) return decoded.trim();
  }
  throw new Error(
    "not a minisign key or signature (missing untrusted comment)",
  );
}

function lines(text) {
  return unwrap(text)
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
}

/** Parse a public key → `{ keyId, publicKey }` (keyId as upper-case hex). */
export function parsePublicKey(text) {
  const [, b64] = lines(text);
  const raw = Buffer.from(b64 ?? "", "base64");
  if (raw.length !== 42 || raw.subarray(0, 2).toString() !== "Ed") {
    throw new Error("invalid minisign public key");
  }
  return {
    keyId: keyIdHex(raw.subarray(2, 10)),
    publicKey: raw.subarray(10),
  };
}

/** Parse a signature → `{ algorithm, keyId, signature, trustedComment, globalSignature }`. */
export function parseSignature(text) {
  const l = lines(text);
  const raw = Buffer.from(l[1] ?? "", "base64");
  const alg = raw.subarray(0, 2).toString();
  if (raw.length !== 74 || (alg !== "Ed" && alg !== "ED")) {
    throw new Error("invalid minisign signature");
  }
  const tc = l[2] ?? "";
  if (!tc.startsWith("trusted comment: ")) {
    throw new Error("minisign signature has no trusted comment");
  }
  return {
    algorithm: alg,
    keyId: keyIdHex(raw.subarray(2, 10)),
    signature: raw.subarray(10),
    trustedComment: tc.slice("trusted comment: ".length),
    globalSignature: Buffer.from(l[3] ?? "", "base64"),
  };
}

// minisign stores the key id little-endian; print it the way `minisign` does.
function keyIdHex(bytes) {
  return Buffer.from(bytes).reverse().toString("hex").toUpperCase();
}

function edKey(publicKey) {
  return crypto.createPublicKey({
    key: { kty: "OKP", crv: "Ed25519", x: publicKey.toString("base64url") },
    format: "jwk",
  });
}

/**
 * Verify `data` against `signatureText` with `publicKeyText`. Returns
 * `{ ok: true, keyId, trustedComment }` or `{ ok: false, reason }`.
 */
export function verify(data, signatureText, publicKeyText) {
  let pk;
  let sig;
  try {
    pk = parsePublicKey(publicKeyText);
    sig = parseSignature(signatureText);
  } catch (e) {
    return { ok: false, reason: e.message };
  }
  if (pk.keyId !== sig.keyId) {
    return {
      ok: false,
      reason: `signed with key ${sig.keyId}, expected ${pk.keyId}`,
    };
  }
  const key = edKey(pk.publicKey);
  const message =
    sig.algorithm === "ED"
      ? crypto.createHash("blake2b512").update(data).digest()
      : Buffer.from(data);
  if (!crypto.verify(null, message, key, sig.signature)) {
    return { ok: false, reason: "signature does not match the data" };
  }
  const global = Buffer.concat([
    sig.signature,
    Buffer.from(sig.trustedComment, "utf8"),
  ]);
  if (
    sig.globalSignature.length !== 64 ||
    !crypto.verify(null, global, key, sig.globalSignature)
  ) {
    return { ok: false, reason: "trusted comment signature is invalid" };
  }
  return { ok: true, keyId: pk.keyId, trustedComment: sig.trustedComment };
}

/** Throwaway key pair for tests → `{ publicKeyText, privateKey, keyId }`. */
export function generateKeyPair() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const x = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url");
  const id = crypto.randomBytes(8);
  const keyId = keyIdHex(id);
  const raw = Buffer.concat([Buffer.from("Ed"), id, x]);
  const publicKeyText = `untrusted comment: minisign public key: ${keyId}\n${raw.toString("base64")}\n`;
  return { publicKeyText, privateKey, id };
}

/** Sign like `tauri signer sign` (prehashed, base64-wrapped). Tests only. */
export function sign(data, { privateKey, id }, comment = "file:test") {
  const digest = crypto.createHash("blake2b512").update(data).digest();
  const sig = crypto.sign(null, digest, privateKey);
  const trusted = `timestamp:0\t${comment}`;
  const global = crypto.sign(
    null,
    Buffer.concat([sig, Buffer.from(trusted)]),
    privateKey,
  );
  const raw = Buffer.concat([Buffer.from("ED"), id, sig]);
  const text =
    "untrusted comment: signature from tauri secret key\n" +
    `${raw.toString("base64")}\n` +
    `trusted comment: ${trusted}\n` +
    `${global.toString("base64")}\n`;
  return Buffer.from(text).toString("base64");
}
