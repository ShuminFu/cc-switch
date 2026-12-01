import type { KeyObject } from "node:crypto";

export declare function unwrap(text: string): string;
export declare function parsePublicKey(text: string): {
  keyId: string;
  publicKey: Buffer;
};
export declare function parseSignature(text: string): {
  algorithm: "Ed" | "ED";
  keyId: string;
  signature: Buffer;
  trustedComment: string;
  globalSignature: Buffer;
};
export type VerifyResult =
  | { ok: true; keyId: string; trustedComment: string }
  | { ok: false; reason: string };
export declare function verify(
  data: Buffer | string,
  signatureText: string,
  publicKeyText: string,
): VerifyResult;
export interface TestKeyPair {
  publicKeyText: string;
  privateKey: KeyObject;
  id: Buffer;
}
export declare function generateKeyPair(): TestKeyPair;
export declare function sign(
  data: Buffer | string,
  key: TestKeyPair,
  comment?: string,
): string;
