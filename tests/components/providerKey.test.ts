import { describe, expect, it } from "vitest";
import {
  isProviderKeyDuplicate,
  isProviderKeyMalformed,
  providerKeyIssueMessage,
  sanitizeProviderKeyInput,
  validateProviderKey,
} from "@/components/providers/forms/helpers/providerKey";

const base = {
  key: "my-provider",
  existingKeys: ["taken"],
  isLocked: false,
  isLockStateLoading: false,
};

describe("validateProviderKey (CCS-098)", () => {
  it("accepts a well-formed unused key", () => {
    expect(validateProviderKey(base)).toBeNull();
  });

  it.each([
    [{ key: "  " }, "required"],
    [{ key: "Bad_Key" }, "invalid"],
    [{ key: "trailing-" }, "invalid"],
    [{ key: "a--b" }, "invalid"],
    [{ isLockStateLoading: true }, "loading"],
    [{ key: "taken" }, "duplicate"],
  ] as const)("%o -> %s", (override, issue) => {
    expect(validateProviderKey({ ...base, ...override })).toBe(issue);
  });

  it("reports issues in required → invalid → loading → duplicate order", () => {
    expect(
      validateProviderKey({ ...base, key: "", isLockStateLoading: true }),
    ).toBe("required");
    expect(
      validateProviderKey({ ...base, key: "X", isLockStateLoading: true }),
    ).toBe("invalid");
    expect(
      validateProviderKey({ ...base, key: "taken", isLockStateLoading: true }),
    ).toBe("loading");
  });

  it("allows a locked key that is also listed as existing", () => {
    expect(
      validateProviderKey({ ...base, key: "taken", isLocked: true }),
    ).toBeNull();
    expect(
      isProviderKeyDuplicate({
        key: "taken",
        existingKeys: ["taken"],
        isLocked: true,
      }),
    ).toBe(false);
  });

  it("sanitizes typed input and flags malformed keys only when non-empty", () => {
    expect(sanitizeProviderKeyInput("My Provider_1!")).toBe("myprovider1");
    expect(isProviderKeyMalformed("")).toBe(false);
    expect(isProviderKeyMalformed("-x")).toBe(true);
  });

  it("maps issues to each app's i18n namespace", () => {
    const t = (key: string) => key;
    expect(providerKeyIssueMessage(t, "opencode", "required")).toBe(
      "opencode.providerKeyRequired",
    );
    expect(providerKeyIssueMessage(t, "openclaw", "duplicate")).toBe(
      "openclaw.providerKeyDuplicate",
    );
    expect(providerKeyIssueMessage(t, "hermes", "invalid")).toBe(
      "hermes.form.providerKeyInvalid",
    );
    expect(providerKeyIssueMessage(t, "hermes", "loading")).toBe(
      "providerForm.providerKeyStatusLoading",
    );
  });
});
