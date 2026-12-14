import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ProviderHealthBadge } from "@/components/providers/ProviderHealthBadge";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && "seconds" in options ? `${key}:${options.seconds}` : key,
  }),
}));

describe("ProviderHealthBadge circuit state", () => {
  it("shows Open with the time until the next probe", () => {
    render(
      <ProviderHealthBadge
        consecutiveFailures={0}
        isHealthy
        circuitState="open"
        secondsUntilHalfOpen={42}
      />,
    );
    // An error-rate trip can open the breaker with zero consecutive failures.
    expect(
      screen.getByText("health.circuitOpen · health.nextProbeIn:42"),
    ).toBeInTheDocument();
  });

  it("shows probe-on-next-request once the open timeout elapsed", () => {
    render(
      <ProviderHealthBadge
        consecutiveFailures={5}
        circuitState="open"
        secondsUntilHalfOpen={null}
        probeOnNextRequest
      />,
    );
    expect(
      screen.getByText("health.circuitOpen · health.probeOnNextRequest"),
    ).toBeInTheDocument();
  });

  it("shows HalfOpen as probing", () => {
    render(
      <ProviderHealthBadge consecutiveFailures={3} circuitState="half_open" />,
    );
    expect(screen.getByText("health.halfOpen")).toBeInTheDocument();
  });

  it("falls back to the stored health without live state", () => {
    render(<ProviderHealthBadge consecutiveFailures={0} />);
    expect(screen.getByText("health.operational")).toBeInTheDocument();
  });
});
