import { describe, expect, it } from "vitest";
import {
  PROVIDER_KEY_PATTERN,
  getProviderKeyInlineIssues,
  sanitizeProviderKeyInput,
  validateProviderKey,
} from "@/components/providers/forms/helpers/validateProviderKey";

const opts = (
  overrides: Partial<{
    existingKeys: string[];
    locked: boolean;
    lockLoading: boolean;
  }> = {},
) => ({
  existingKeys: ["taken"],
  locked: false,
  lockLoading: false,
  ...overrides,
});

describe("validateProviderKey", () => {
  it("reports codes in order: required, invalid, loading, duplicate", () => {
    expect(validateProviderKey("", opts({ lockLoading: true }))).toBe(
      "required",
    );
    expect(validateProviderKey("   ", opts())).toBe("required");
    // invalid wins over loading and duplicate
    expect(validateProviderKey("Bad_Key", opts({ lockLoading: true }))).toBe(
      "invalid",
    );
    // loading wins over duplicate
    expect(validateProviderKey("taken", opts({ lockLoading: true }))).toBe(
      "loading",
    );
    expect(validateProviderKey("taken", opts())).toBe("duplicate");
    expect(validateProviderKey("fresh-key", opts())).toBeNull();
  });

  it("rejects keys that do not match the slug pattern", () => {
    for (const key of ["-a", "a-", "a--b", "a_b", "A", "a b"]) {
      expect(validateProviderKey(key, opts())).toBe("invalid");
    }
    for (const key of ["a", "a1", "a-b-c", "123"]) {
      expect(PROVIDER_KEY_PATTERN.test(key)).toBe(true);
    }
  });

  it("ignores duplicates when the key is locked", () => {
    expect(validateProviderKey("taken", opts({ locked: true }))).toBeNull();
  });
});

describe("getProviderKeyInlineIssues", () => {
  it("does not flag an empty key as invalid", () => {
    expect(getProviderKeyInlineIssues("", opts())).toEqual({
      invalid: false,
      duplicate: false,
    });
    expect(
      getProviderKeyInlineIssues("", opts({ existingKeys: [""] })),
    ).toEqual({ invalid: false, duplicate: false });
  });

  it("can report invalid and duplicate together", () => {
    expect(
      getProviderKeyInlineIssues("a--b", opts({ existingKeys: ["a--b"] })),
    ).toEqual({ invalid: true, duplicate: true });
  });

  it("ignores duplicates when the key is locked", () => {
    expect(getProviderKeyInlineIssues("taken", opts({ locked: true }))).toEqual(
      { invalid: false, duplicate: false },
    );
  });
});

describe("sanitizeProviderKeyInput", () => {
  it("lowercases and strips characters outside [a-z0-9-]", () => {
    expect(sanitizeProviderKeyInput("My_Provider 2!-x")).toBe("myprovider2-x");
  });
});
