import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProviderDataStateBadge } from "@/components/providers/ProviderDataStateBadge";
import type { Provider } from "@/types";
import { useRealZhLocale } from "../utils/realLocale";

const base: Provider = {
  id: "p",
  name: "P",
  settingsConfig: {},
};

describe("ProviderDataStateBadge (FIX-21 / FIX-27)", () => {
  useRealZhLocale();

  it("renders nothing for a healthy provider", () => {
    const { container } = render(<ProviderDataStateBadge provider={base} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("flags a corrupt row as read-only with a repair hint", () => {
    render(
      <ProviderDataStateBadge
        provider={{ ...base, meta: { loadError: "settings_config" } }}
      />,
    );
    const badge = screen.getByRole("status");
    expect(badge).toHaveTextContent("已损坏 · 只读");
    expect(badge.getAttribute("title")).toContain("settings_config");
    expect(badge.getAttribute("title")).toContain("恢复备份");
  });

  it("shows the key-unavailable state", () => {
    render(
      <ProviderDataStateBadge
        provider={{ ...base, meta: { keyUnavailable: true } }}
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("密钥不可用");
  });
});
