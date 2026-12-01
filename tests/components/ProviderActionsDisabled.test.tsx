// A11Y-04 (QA-09 finding): unavailable provider actions are exposed as
// disabled, not only greyed out.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ProviderActions } from "@/components/providers/ProviderActions";

function renderActions(
  overrides: Partial<Parameters<typeof ProviderActions>[0]> = {},
) {
  const props = {
    appId: "claude" as const,
    isCurrent: false,
    onSwitch: vi.fn(),
    onEdit: vi.fn(),
    onDuplicate: vi.fn(),
    onDelete: vi.fn(),
    ...overrides,
  };
  render(<ProviderActions {...props} />);
  return props;
}

const byTitle = (title: string) =>
  screen.getByTitle(title).closest("button") ?? screen.getByTitle(title);

describe("ProviderActions disabled state", () => {
  it("delete on the current provider is aria-disabled and does nothing", () => {
    const props = renderActions({ isCurrent: true });
    const del = byTitle("common.delete");
    expect(del).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(del);
    expect(props.onDelete).not.toHaveBeenCalled();
  });

  it("delete on another provider is enabled", () => {
    const props = renderActions();
    const del = byTitle("common.delete");
    expect(del).toHaveAttribute("aria-disabled", "false");
    fireEvent.click(del);
    expect(props.onDelete).toHaveBeenCalledTimes(1);
  });

  it("connectivity check and usage without handlers are aria-disabled", () => {
    renderActions();
    expect(byTitle("provider.connectivityCheck")).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(byTitle("provider.configureUsage")).toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("with handlers they are enabled", () => {
    const onTest = vi.fn();
    const onConfigureUsage = vi.fn();
    renderActions({ onTest, onConfigureUsage });
    const check = byTitle("provider.connectivityCheck");
    const usage = byTitle("provider.configureUsage");
    expect(check).toHaveAttribute("aria-disabled", "false");
    expect(usage).toHaveAttribute("aria-disabled", "false");
    fireEvent.click(check);
    fireEvent.click(usage);
    expect(onTest).toHaveBeenCalledTimes(1);
    expect(onConfigureUsage).toHaveBeenCalledTimes(1);
  });

  it("a running check is disabled", () => {
    renderActions({ onTest: vi.fn(), isTesting: true });
    const check = byTitle("provider.connectivityCheck");
    expect(check).toBeDisabled();
    expect(check).toHaveAttribute("aria-disabled", "true");
  });
});
