import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import { ProviderActions } from "@/components/providers/ProviderActions";

type Props = ComponentProps<typeof ProviderActions>;

function setup(overrides: Partial<Props> = {}) {
  const props: Props = {
    appId: "claude",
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

const btn = (name: string) => screen.getByRole("button", { name });

describe("ProviderActions (QA-09)", () => {
  it("switches, edits, duplicates, tests, configures usage and deletes a provider", () => {
    const onTest = vi.fn();
    const onConfigureUsage = vi.fn();
    const onOpenTerminal = vi.fn();
    const props = setup({ onTest, onConfigureUsage, onOpenTerminal });

    fireEvent.click(btn("provider.enable"));
    fireEvent.click(btn("common.edit"));
    fireEvent.click(btn("provider.duplicate"));
    fireEvent.click(btn("provider.connectivityCheck"));
    fireEvent.click(btn("provider.configureUsage"));
    fireEvent.click(btn("provider.openTerminal"));
    fireEvent.click(btn("common.delete"));

    expect(props.onSwitch).toHaveBeenCalledTimes(1);
    expect(props.onEdit).toHaveBeenCalledTimes(1);
    expect(props.onDuplicate).toHaveBeenCalledTimes(1);
    expect(onTest).toHaveBeenCalledTimes(1);
    expect(onConfigureUsage).toHaveBeenCalledTimes(1);
    expect(onOpenTerminal).toHaveBeenCalledTimes(1);
    expect(props.onDelete).toHaveBeenCalledTimes(1);
  });

  it("disables the switch and ignores delete for the current provider", () => {
    const props = setup({ isCurrent: true });

    expect(btn("provider.inUse")).toBeDisabled();
    fireEvent.click(btn("common.delete"));
    expect(props.onDelete).not.toHaveBeenCalled();
    // No terminal button without a handler; test/usage do nothing without one.
    expect(
      screen.queryByRole("button", { name: "provider.openTerminal" }),
    ).not.toBeInTheDocument();
    fireEvent.click(btn("provider.connectivityCheck"));
    fireEvent.click(btn("provider.configureUsage"));
  });

  it("disables the connectivity check while a test is running", () => {
    setup({ onTest: vi.fn(), isTesting: true });
    expect(btn("provider.connectivityCheck")).toBeDisabled();
  });

  it("blocks enabling an official provider under proxy takeover and explains why", () => {
    const props = setup({
      isProxyTakeover: true,
      isOfficialBlockedByProxy: true,
    });
    const enable = btn("provider.enable");
    expect(enable).toBeDisabled();
    expect(enable.parentElement).toHaveAttribute(
      "title",
      "provider.blockedByProxyHint",
    );
    fireEvent.click(enable);
    expect(props.onSwitch).not.toHaveBeenCalled();
  });

  it("switches normally under takeover when the provider is routable", () => {
    const props = setup({ isProxyTakeover: true });
    fireEvent.click(btn("provider.enable"));
    expect(props.onSwitch).toHaveBeenCalledTimes(1);
  });

  describe("failover mode", () => {
    it("adds a provider to the failover queue", () => {
      const onToggleFailover = vi.fn();
      setup({ isAutoFailoverEnabled: true, onToggleFailover });
      fireEvent.click(btn("failover.addQueue"));
      expect(onToggleFailover).toHaveBeenCalledWith(true);
    });

    it("removes a queued provider from the failover queue", () => {
      const onToggleFailover = vi.fn();
      const props = setup({
        isAutoFailoverEnabled: true,
        isInFailoverQueue: true,
        onToggleFailover,
      });
      fireEvent.click(btn("failover.inQueue"));
      expect(onToggleFailover).toHaveBeenCalledWith(false);
      expect(props.onSwitch).not.toHaveBeenCalled();
    });
  });

  describe("additive apps (OpenCode)", () => {
    it("adds a provider to the live config", () => {
      const props = setup({ appId: "opencode", isInConfig: false });
      fireEvent.click(btn("provider.addToConfig"));
      expect(props.onSwitch).toHaveBeenCalledTimes(1);
    });

    it("removes a provider from the live config", () => {
      const onRemoveFromConfig = vi.fn();
      const props = setup({
        appId: "opencode",
        isInConfig: true,
        onRemoveFromConfig,
      });
      fireEvent.click(btn("provider.removeFromConfig"));
      expect(onRemoveFromConfig).toHaveBeenCalledTimes(1);
      expect(props.onDelete).not.toHaveBeenCalled();
    });

    it("falls back to delete when there is no remove handler", () => {
      const props = setup({ appId: "opencode", isInConfig: true });
      fireEvent.click(btn("provider.removeFromConfig"));
      expect(props.onDelete).toHaveBeenCalledTimes(1);
    });

    it("ignores failover props", () => {
      const onToggleFailover = vi.fn();
      setup({
        appId: "opencode",
        isAutoFailoverEnabled: true,
        onToggleFailover,
      });
      expect(
        screen.queryByRole("button", { name: "failover.addQueue" }),
      ).not.toBeInTheDocument();
    });
  });

  describe("OMO providers", () => {
    it("enables an inactive OMO provider", () => {
      const props = setup({ appId: "opencode", isOmo: true });
      fireEvent.click(btn("provider.enable"));
      expect(props.onSwitch).toHaveBeenCalledTimes(1);
    });

    it("disables the active OMO provider and still allows deleting it", () => {
      const onDisableOmo = vi.fn();
      const props = setup({
        appId: "opencode",
        isOmo: true,
        isCurrent: true,
        onDisableOmo,
      });
      fireEvent.click(btn("provider.inUse"));
      expect(onDisableOmo).toHaveBeenCalledTimes(1);
      fireEvent.click(btn("common.delete"));
      expect(props.onDelete).toHaveBeenCalledTimes(1);
    });
  });

  describe("default model (OpenClaw)", () => {
    it("sets a provider as default", () => {
      const onSetAsDefault = vi.fn();
      setup({ appId: "openclaw", isInConfig: true, onSetAsDefault });
      fireEvent.click(btn("provider.setAsDefault"));
      expect(onSetAsDefault).toHaveBeenCalledTimes(1);
    });

    it("cannot remove the default model's provider", () => {
      const onSetAsDefault = vi.fn();
      setup({
        appId: "openclaw",
        isInConfig: true,
        isDefaultModel: true,
        onSetAsDefault,
      });
      expect(btn("provider.isDefault")).toBeDisabled();
      expect(btn("provider.removeFromConfig")).toBeDisabled();
    });
  });

  describe("Hermes read-only entries", () => {
    it("uses the model-provider wording for the activate button", () => {
      const onSetAsDefault = vi.fn();
      setup({ appId: "hermes", isInConfig: true, onSetAsDefault });
      // Both the "use this" button and the add/remove toggle are present.
      fireEvent.click(
        screen.getAllByRole("button", { name: "provider.enable" })[0],
      );
      expect(onSetAsDefault).toHaveBeenCalledTimes(1);
    });

    it("blocks edit and delete with a hint", () => {
      const props = setup({
        appId: "hermes",
        isInConfig: true,
        isReadOnly: true,
      });
      const [edit, del] = screen.getAllByRole("button", {
        name: "provider.managedByHermesHint",
      });
      expect(edit).toBeDisabled();
      fireEvent.click(del);
      expect(props.onEdit).not.toHaveBeenCalled();
      expect(props.onDelete).not.toHaveBeenCalled();
    });
  });
});
