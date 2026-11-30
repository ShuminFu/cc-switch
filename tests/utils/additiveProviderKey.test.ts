import { describe, expect, it } from "vitest";
import { validateAdditiveProviderKey } from "@/components/providers/forms/helpers/additiveProviderKey";

const base = {
  key: "my-provider",
  messagePrefix: "opencode",
  lockStateLoading: false,
  locked: false,
  existingKeys: ["other"],
};

describe("validateAdditiveProviderKey (REF-19)", () => {
  it.each([
    ["valid key", base, null],
    ["empty", { ...base, key: "  " }, "opencode.providerKeyRequired"],
    [
      "uppercase",
      { ...base, key: "MyProvider" },
      "opencode.providerKeyInvalid",
    ],
    ["double dash", { ...base, key: "a--b" }, "opencode.providerKeyInvalid"],
    [
      "lock state loading",
      { ...base, lockStateLoading: true },
      "providerForm.providerKeyStatusLoading",
    ],
    [
      "duplicate",
      { ...base, existingKeys: ["my-provider"] },
      "opencode.providerKeyDuplicate",
    ],
    [
      "locked key is not a duplicate",
      { ...base, locked: true, existingKeys: ["my-provider"] },
      null,
    ],
    [
      "hermes prefix",
      { ...base, key: "", messagePrefix: "hermes.form" },
      "hermes.form.providerKeyRequired",
    ],
  ])("%s", (_name, check, expected) => {
    expect(validateAdditiveProviderKey(check)).toBe(expected);
  });
});
