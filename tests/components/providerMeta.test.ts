import { describe, expect, it } from "vitest";
import type { ProviderMeta } from "@/types";
import { applyPresetPartnerMeta } from "@/components/providers/forms/helpers/providerMeta";

describe("applyPresetPartnerMeta", () => {
  it.each([
    {
      label: "partner with promotion key",
      preset: { isPartner: true, partnerPromotionKey: "x" },
      expected: { isPartner: true, partnerPromotionKey: "x" },
    },
    {
      label: "promotion key only",
      preset: { partnerPromotionKey: "google-official" },
      expected: { partnerPromotionKey: "google-official" },
    },
    {
      label: "partner flag only",
      preset: { isPartner: true },
      expected: { isPartner: true },
    },
  ])("creates meta for a preset with $label", ({ preset, expected }) => {
    expect(applyPresetPartnerMeta(undefined, preset)).toEqual(expected);
  });

  it.each([
    { label: "null", preset: null },
    { label: "undefined", preset: undefined },
    { label: "no partner flags", preset: {} },
    {
      label: "isPartner false and empty key",
      preset: { isPartner: false, partnerPromotionKey: "" },
    },
  ])("returns the input meta unchanged for a $label preset", ({ preset }) => {
    const meta: ProviderMeta = { endpointAutoSelect: true };
    expect(applyPresetPartnerMeta(meta, preset)).toBe(meta);
    expect(applyPresetPartnerMeta(undefined, preset)).toBeUndefined();
  });

  it("keeps existing meta keys, including custom endpoints", () => {
    const meta: ProviderMeta = {
      custom_endpoints: {
        "https://mirror.example.com": {
          url: "https://mirror.example.com",
          addedAt: 1,
        },
      },
      endpointAutoSelect: false,
    };

    const result = applyPresetPartnerMeta(meta, {
      isPartner: true,
      partnerPromotionKey: "patewayai",
    });

    expect(result).toEqual({
      ...meta,
      isPartner: true,
      partnerPromotionKey: "patewayai",
    });
    expect(result).not.toBe(meta);
    expect(meta).not.toHaveProperty("isPartner");
  });

  it("never writes isPartner: false", () => {
    expect(
      applyPresetPartnerMeta(
        { isPartner: true },
        { isPartner: false, partnerPromotionKey: "promo" },
      ),
    ).toEqual({ isPartner: true, partnerPromotionKey: "promo" });
    expect(
      applyPresetPartnerMeta(undefined, {
        isPartner: false,
        partnerPromotionKey: "promo",
      }),
    ).not.toHaveProperty("isPartner");
  });
});
