import { describe, expect, it } from "vitest";
import {
  convertAmount,
  effectiveDisplayCurrency,
  formatCurrencyAmount,
  formatMoney,
  isCurrencyCode,
  rateFor,
} from "@/lib/fx";

const fx = { displayCurrency: "CNY", rates: { CNY: 7.2, EUR: 0.9 } };

describe("fx helpers", () => {
  it("converts through USD", () => {
    expect(rateFor(fx, "usd")).toBe(1);
    expect(convertAmount(10, "USD", "CNY", fx)).toBeCloseTo(72);
    expect(convertAmount(72, "CNY", "USD", fx)).toBeCloseTo(10);
    expect(convertAmount(7.2, "CNY", "EUR", fx)).toBeCloseTo(0.9);
    expect(convertAmount(1, "USD", "JPY", fx)).toBeUndefined();
  });

  it("formats in the display currency and falls back to USD without a rate", () => {
    expect(formatMoney(10, 2, fx, "en-US")).toBe("CN¥72.00");
    expect(formatMoney(10, 2, { displayCurrency: "USD", rates: {} })).toBe(
      "$10.00",
    );
    expect(formatMoney(10, 2, { displayCurrency: "JPY", rates: {} })).toBe(
      "$10.00",
    );
    expect(formatMoney(1.5, 4, undefined)).toBe("$1.5000");
  });

  it("recognises currency codes", () => {
    expect(isCurrencyCode("CNY")).toBe(true);
    expect(isCurrencyCode(" usd ")).toBe(true);
    expect(isCurrencyCode("tokens")).toBe(false);
    expect(isCurrencyCode(null)).toBe(false);
  });

  it("resolves the effective display currency and formats converted amounts", () => {
    expect(effectiveDisplayCurrency(fx)).toBe("CNY");
    expect(
      effectiveDisplayCurrency({ displayCurrency: "JPY", rates: {} }),
    ).toBe("USD");
    expect(effectiveDisplayCurrency(undefined)).toBe("USD");
    expect(formatCurrencyAmount(72, "CNY", 0, "en-US")).toBe("CN¥72");
    expect(formatCurrencyAmount(0.5, "USD", 2)).toBe("$0.50");
  });
});
