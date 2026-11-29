import { describe, expect, it } from "vitest";
import { generateUniqueProviderCopyKey } from "@/hooks/useProviderListHandlers";

describe("generateUniqueProviderCopyKey (CCS-213)", () => {
  it("appends -copy when free", () => {
    expect(generateUniqueProviderCopyKey("acme", ["acme"])).toBe("acme-copy");
  });

  it("adds a counter when -copy is taken", () => {
    expect(
      generateUniqueProviderCopyKey("acme", [
        "acme",
        "acme-copy",
        "acme-copy-2",
      ]),
    ).toBe("acme-copy-3");
  });
});
