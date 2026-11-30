import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { SettingsFormState } from "@/hooks/useSettings";
import ObservabilitySettings from "@/components/settings/ObservabilitySettings";

describe("observability settings (CCS-707)", () => {
  it("metrics endpoint defaults to off and saves proxyMetricsEnabled", () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    render(
      <ObservabilitySettings
        settings={{} as SettingsFormState}
        onAutoSave={onAutoSave}
      />,
    );
    const toggle = screen.getByRole("switch", {
      name: "proxy.observability.metrics",
    });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    fireEvent.click(toggle);
    expect(onAutoSave).toHaveBeenCalledWith({ proxyMetricsEnabled: true });
  });
});
