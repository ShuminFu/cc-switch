import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";

import { DeepLinkSignatureBadge } from "@/components/deeplink/DeepLinkSignatureBadge";
import { parseTrustedKeys } from "@/components/settings/TrustedDeeplinkKeysSettings";

describe("SR-03: deep link signature badge", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  it("shows a badge for verified links", () => {
    render(
      <DeepLinkSignatureBadge status="verified" keyId="0706050403020107" />,
    );
    const badge = screen.getByTestId("deeplink-signature-verified");
    expect(badge.textContent).toContain("Signed by a trusted key");
    expect(badge.getAttribute("title")).toBe("Key ID 0706050403020107");
    expect(screen.queryByTestId("deeplink-signature-warning")).toBeNull();
  });

  it("warns about unsigned links", () => {
    render(<DeepLinkSignatureBadge status="unsigned" />);
    expect(
      screen.getByTestId("deeplink-signature-warning").textContent,
    ).toContain("This link is not signed");
  });

  it("warns about links signed by an unknown key", () => {
    render(<DeepLinkSignatureBadge status="unknown_key" />);
    expect(
      screen.getByTestId("deeplink-signature-warning").textContent,
    ).toContain("not by a key you trust");
  });

  it("treats a missing status (older backend) as unsigned", () => {
    render(<DeepLinkSignatureBadge />);
    expect(screen.getByTestId("deeplink-signature-warning")).toBeTruthy();
  });
});

describe("SR-03: trusted key list parsing", () => {
  it("keeps one key per line and drops comments and blanks", () => {
    expect(
      parseTrustedKeys(
        "untrusted comment: minisign public key\nRWQabc\n\n  RWQdef  \r\n",
      ),
    ).toEqual(["RWQabc", "RWQdef"]);
  });
});
