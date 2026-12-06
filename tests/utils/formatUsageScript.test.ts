import { describe, expect, it } from "vitest";
import { formatUsageScript } from "@/utils/formatUsageScript";

describe("formatUsageScript", () => {
  it("formats code with the usage editor's prettier options", async () => {
    await expect(formatUsageScript("const a=1")).resolves.toBe("const a = 1;");
  });

  it("uses double quotes and trims the trailing newline", async () => {
    const formatted = await formatUsageScript(
      "({request:{url:'https://example.com',method:'GET'}})",
    );

    expect(formatted).toBe(
      '({ request: { url: "https://example.com", method: "GET" } });',
    );
  });

  it("rejects invalid code", async () => {
    await expect(formatUsageScript("const = ;")).rejects.toThrow();
  });
});
