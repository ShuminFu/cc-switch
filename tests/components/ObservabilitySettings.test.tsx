import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { SettingsFormState } from "@/hooks/useSettings";
import ObservabilitySettings, {
  isValidOtelEndpoint,
} from "@/components/settings/ObservabilitySettings";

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

describe("OpenTelemetry export settings (CCS-708)", () => {
  it("export and prompt capture default to off", () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    render(
      <ObservabilitySettings
        settings={{} as SettingsFormState}
        onAutoSave={onAutoSave}
      />,
    );
    for (const name of [
      "proxy.observability.otel",
      "proxy.observability.otelCaptureContent",
    ]) {
      expect(screen.getByRole("switch", { name })).toHaveAttribute(
        "aria-checked",
        "false",
      );
    }
    fireEvent.click(
      screen.getByRole("switch", { name: "proxy.observability.otel" }),
    );
    expect(onAutoSave).toHaveBeenCalledWith({ proxyOtelEnabled: true });
  });

  it("saves a valid endpoint on blur and rejects other schemes", () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    render(
      <ObservabilitySettings
        settings={{} as SettingsFormState}
        onAutoSave={onAutoSave}
      />,
    );
    const input = screen.getByLabelText("proxy.observability.otelEndpoint");
    fireEvent.change(input, { target: { value: "ftp://collector" } });
    fireEvent.blur(input);
    expect(onAutoSave).not.toHaveBeenCalled();
    expect(
      screen.getByText("proxy.observability.otelEndpointInvalid"),
    ).toBeInTheDocument();

    fireEvent.change(input, { target: { value: " http://localhost:4318 " } });
    fireEvent.blur(input);
    expect(onAutoSave).toHaveBeenCalledWith({
      proxyOtelEndpoint: "http://localhost:4318",
    });
  });

  it("validates endpoints", () => {
    expect(isValidOtelEndpoint("")).toBe(true);
    expect(isValidOtelEndpoint("https://otel.example:4318")).toBe(true);
    expect(isValidOtelEndpoint("localhost:4318")).toBe(false);
  });
});

describe("OTLP collector headers (CCS-913)", () => {
  it("is a masked field saved on blur", () => {
    const onAutoSave = vi.fn().mockResolvedValue(true);
    render(
      <ObservabilitySettings
        settings={{} as SettingsFormState}
        onAutoSave={onAutoSave}
      />,
    );
    const input = screen.getByLabelText("proxy.observability.otelHeaders");
    expect(input).toHaveAttribute("type", "password");
    fireEvent.change(input, {
      target: { value: " Authorization=Bearer abc " },
    });
    fireEvent.blur(input);
    expect(onAutoSave).toHaveBeenCalledWith({
      proxyOtelHeaders: "Authorization=Bearer abc",
    });
  });
});
