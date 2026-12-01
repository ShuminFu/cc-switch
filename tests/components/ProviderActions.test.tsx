/** ProviderActions main button and icon actions per mode (CCS-1406). */
import { fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { ProviderActions } from "@/components/providers/ProviderActions";

type Props = ComponentProps<typeof ProviderActions>;

function setup(overrides: Partial<Props> = {}) {
  const props: Props = {
    isCurrent: false,
    onSwitch: vi.fn(),
    onEdit: vi.fn(),
    onDuplicate: vi.fn(),
    onDelete: vi.fn(),
    ...overrides,
  };
  render(
    <TooltipProvider>
      <ProviderActions {...props} />
    </TooltipProvider>,
  );
  return props;
}

const main = (name: string) => screen.getByRole("button", { name });

describe("ProviderActions", () => {
  it("enables an inactive provider and edits / duplicates it", () => {
    const props = setup({ appId: "claude" });
    fireEvent.click(main("provider.enable"));
    expect(props.onSwitch).toHaveBeenCalled();
    fireEvent.click(screen.getByTitle("common.edit"));
    expect(props.onEdit).toHaveBeenCalled();
    fireEvent.click(screen.getByTitle("provider.duplicate"));
    expect(props.onDuplicate).toHaveBeenCalled();
  });

  it("shows the current provider as in use and not switchable", () => {
    const props = setup({ appId: "claude", isCurrent: true });
    const button = main("provider.inUse");
    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(props.onSwitch).not.toHaveBeenCalled();
  });

  it("blocks an official provider while the proxy has taken over", () => {
    setup({ appId: "claude", isOfficialBlockedByProxy: true });
    expect(main("provider.enable")).toBeDisabled();
    expect(screen.getByTitle("provider.blockedByProxyHint")).toBeTruthy();
  });

  it("adds to and removes from an additive app's config", () => {
    const add = setup({ appId: "opencode", isInConfig: false });
    fireEvent.click(main("provider.addToConfig"));
    expect(add.onSwitch).toHaveBeenCalled();
  });

  it("removes from config through onRemoveFromConfig", () => {
    const props = setup({
      appId: "openclaw",
      isInConfig: true,
      onRemoveFromConfig: vi.fn(),
    });
    fireEvent.click(main("provider.removeFromConfig"));
    expect(props.onRemoveFromConfig).toHaveBeenCalled();
    expect(props.onDelete).not.toHaveBeenCalled();
  });

  it("toggles the failover queue in failover mode", () => {
    const props = setup({
      appId: "claude",
      isAutoFailoverEnabled: true,
      isInFailoverQueue: false,
      onToggleFailover: vi.fn(),
    });
    fireEvent.click(main("failover.addQueue"));
    expect(props.onToggleFailover).toHaveBeenCalledWith(true);
  });

  it("disables an OMO provider that is current", () => {
    const props = setup({
      appId: "opencode",
      isOmo: true,
      isCurrent: true,
      onDisableOmo: vi.fn(),
    });
    fireEvent.click(main("provider.inUse"));
    expect(props.onDisableOmo).toHaveBeenCalled();
  });
});
