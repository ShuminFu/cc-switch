/**
 * CCS-1047: `redactSecrets` and its Rust port (`services/diagnostics.rs`)
 * pass the same vectors.
 */
import { describe, expect, it } from "vitest";
import { redactSecrets } from "@/lib/diagnostics";
import vectors from "../fixtures/redaction-vectors.json";

describe("redaction vectors shared with the backend", () => {
  it("has a meaningful set of vectors", () => {
    expect(vectors.length).toBeGreaterThanOrEqual(10);
  });

  it.each(vectors)("redacts $input", ({ input, expected }) => {
    expect(redactSecrets(input)).toBe(expected);
  });
});
