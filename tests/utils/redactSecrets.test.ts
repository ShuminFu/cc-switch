import { describe, expect, it } from "vitest";
import { redactSecrets } from "@/utils/redactSecrets";

describe("redactSecrets (FEAT-05)", () => {
  it("masks provider keys and bearer tokens", () => {
    const out = redactSecrets(
      "use sk-ant-abcdefghijklmnop and Authorization: Bearer abc.def.ghijkl",
    );
    expect(out).not.toContain("abcdefghijklmnop");
    expect(out).not.toContain("abc.def.ghijkl");
    expect(out).toContain("sk-ant-••••");
  });

  it("masks env assignments and JSON secret fields", () => {
    const out = redactSecrets(
      'export OPENAI_API_KEY=sk-12345678\n{"apiKey": "secret-value", "model": "gpt"}',
    );
    expect(out).toContain("OPENAI_API_KEY=••••");
    expect(out).toContain('"apiKey": "••••"');
    expect(out).toContain('"model": "gpt"');
  });

  it("leaves ordinary text alone", () => {
    const text = "The keyboard has a key and a token of thanks.";
    expect(redactSecrets(text)).toBe(text);
  });
});
