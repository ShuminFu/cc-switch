import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ProviderActions } from "@/components/providers/ProviderActions";

function renderPiActions({
  isCurrent = false,
  isInConfig = false,
  isRemovalProtected = false,
  isStateChangeProtected = false,
  isAutoFailoverEnabled = false,
  isInFailoverQueue = false,
  onSwitch = vi.fn(),
  onEdit = vi.fn(),
  onRemoveFromConfig = vi.fn(),
  onDelete = vi.fn(),
  onSetAsDefault = vi.fn(),
  onToggleFailover,
}: {
  isCurrent?: boolean;
  isInConfig?: boolean;
  isRemovalProtected?: boolean;
  isStateChangeProtected?: boolean;
  isAutoFailoverEnabled?: boolean;
  isInFailoverQueue?: boolean;
  onSwitch?: ReturnType<typeof vi.fn>;
  onEdit?: ReturnType<typeof vi.fn>;
  onRemoveFromConfig?: ReturnType<typeof vi.fn>;
  onDelete?: ReturnType<typeof vi.fn>;
  onSetAsDefault?: ReturnType<typeof vi.fn>;
  onToggleFailover?: ReturnType<typeof vi.fn>;
}) {
  render(
    <ProviderActions
      appId="pi"
      isCurrent={isCurrent}
      isInConfig={isInConfig}
      isRemovalProtected={isRemovalProtected}
      isStateChangeProtected={isStateChangeProtected}
      isAutoFailoverEnabled={isAutoFailoverEnabled}
      isInFailoverQueue={isInFailoverQueue}
      onToggleFailover={onToggleFailover}
      onSwitch={onSwitch}
      onRemoveFromConfig={onRemoveFromConfig}
      onSetAsDefault={onSetAsDefault}
      onEdit={onEdit}
      onDuplicate={vi.fn()}
      onDelete={onDelete}
    />,
  );
  return { onSwitch, onEdit, onRemoveFromConfig, onDelete, onSetAsDefault };
}

describe("ProviderActions Pi provider switching", () => {
  it("omits duplication when the caller disallows it", () => {
    render(
      <ProviderActions
        appId="codex"
        isCurrent={false}
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
      />,
    );

    expect(screen.queryByTitle("provider.duplicate")).not.toBeInTheDocument();
  });

  it("enables a provider that is not in Pi", async () => {
    const user = userEvent.setup();
    const { onSwitch } = renderPiActions({});

    await user.click(screen.getByRole("button", { name: "Enable" }));

    expect(onSwitch).toHaveBeenCalledTimes(1);
    expect(
      screen.queryByRole("button", { name: "provider.setAsDefault" }),
    ).not.toBeInTheDocument();
  });

  it("offers removal without a default-selection action", async () => {
    const user = userEvent.setup();
    const { onRemoveFromConfig, onSetAsDefault, onSwitch } = renderPiActions({
      isInConfig: true,
    });

    await user.click(screen.getByRole("button", { name: "Remove" }));

    expect(onRemoveFromConfig).toHaveBeenCalledTimes(1);
    expect(onSetAsDefault).not.toHaveBeenCalled();
    expect(onSwitch).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Set Default" }),
    ).not.toBeInTheDocument();
  });

  it("does not turn Pi's current selection into a UI state", () => {
    renderPiActions({
      isCurrent: true,
      isInConfig: true,
    });

    expect(screen.getByRole("button", { name: "Remove" })).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: "Current Default" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "common.delete" })).toBeEnabled();
  });

  it("fails closed while Pi's authoritative state is unavailable", async () => {
    const user = userEvent.setup();
    const { onSwitch, onEdit, onDelete } = renderPiActions({
      isStateChangeProtected: true,
    });

    const enableButton = screen.getByRole("button", { name: "Enable" });
    const deleteButton = screen.getByRole("button", {
      name: "common.delete",
    });
    const editButton = screen.getByRole("button", { name: "common.edit" });
    expect(enableButton).toBeDisabled();
    expect(deleteButton).toBeDisabled();
    expect(editButton).toBeEnabled();

    await user.click(enableButton);
    await user.click(editButton);
    await user.click(deleteButton);
    expect(onSwitch).not.toHaveBeenCalled();
    expect(onEdit).toHaveBeenCalledTimes(1);
    expect(onDelete).not.toHaveBeenCalled();
  });

  it("keeps Pi in membership mode even if stale failover props are supplied", async () => {
    const user = userEvent.setup();
    const onToggleFailover = vi.fn();
    const { onSwitch } = renderPiActions({
      isAutoFailoverEnabled: true,
      isInFailoverQueue: false,
      onToggleFailover,
    });

    await user.click(screen.getByRole("button", { name: "Enable" }));

    expect(onSwitch).toHaveBeenCalledTimes(1);
    expect(onToggleFailover).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "failover.addQueue" }),
    ).not.toBeInTheDocument();
  });
});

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

describe("ProviderActions", () => {
  it("offers 'copy as shell profile' only when the provider id is known", () => {
    renderActions({ providerId: "p1" });
    expect(
      screen.getByRole("button", {
        name: /env\.profile\.copy|Copy as shell profile/,
      }),
    ).toBeInTheDocument();
  });

  it("hides 'copy as shell profile' without a provider id", () => {
    renderActions();
    expect(
      screen.queryByRole("button", {
        name: /env\.profile\.copy|Copy as shell profile/,
      }),
    ).toBeNull();
  });

  it("shows a disabled pending button instead of Add while live ids load (FE-PROV-51)", () => {
    const props = renderActions({
      appId: "openclaw",
      isInConfig: false,
      isConfigStatusLoading: true,
      onSetAsDefault: vi.fn(),
    });
    expect(
      screen.queryByRole("button", { name: /provider.addToConfig/ }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: /provider.setAsDefault/ }),
    ).toBeNull();
    const pending = screen.getByRole("button", {
      name: /configStatusLoading|Checking the app config/,
    });
    expect(pending).toBeDisabled();
    fireEvent.click(pending);
    expect(props.onSwitch).not.toHaveBeenCalled();
  });

  it("disables Duplicate for read-only (Hermes-managed) providers (FE-PROV-42)", () => {
    const props = renderActions({ appId: "hermes", isReadOnly: true });

    const hint =
      "Defined in Hermes' providers: dict. Edit or remove it via Hermes Web UI.";
    // Edit, Duplicate and Delete all carry the managed hint when read-only.
    const buttons = screen.getAllByTitle(hint);
    expect(buttons).toHaveLength(3);
    // Edit and Duplicate are real disabled buttons.
    expect(buttons[0]).toBeDisabled();
    expect(buttons[1]).toBeDisabled();

    for (const button of buttons) {
      fireEvent.click(button);
    }
    expect(props.onDuplicate).not.toHaveBeenCalled();
    expect(props.onEdit).not.toHaveBeenCalled();
    expect(props.onDelete).not.toHaveBeenCalled();
    expect(screen.queryByTitle("provider.duplicate")).toBeNull();
  });

  it("keeps Duplicate enabled for normal providers", () => {
    const props = renderActions();
    const duplicate = screen.getByTitle("provider.duplicate");
    expect(duplicate).not.toBeDisabled();
    fireEvent.click(duplicate);
    expect(props.onDuplicate).toHaveBeenCalledTimes(1);
  });

  it("disables the main button while a provider mutation is pending (FE-PROV-49)", () => {
    const props = renderActions({ isActionPending: true });
    const main = screen.getByRole("button", { name: /provider.enable/ });
    expect(main).toBeDisabled();
    fireEvent.click(main);
    expect(props.onSwitch).not.toHaveBeenCalled();
  });

  it("allows switching when nothing is pending", () => {
    const props = renderActions();
    fireEvent.click(screen.getByRole("button", { name: /provider.enable/ }));
    expect(props.onSwitch).toHaveBeenCalledTimes(1);
  });
});
