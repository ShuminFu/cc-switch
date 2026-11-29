import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { SyncEncryptionSettings } from "@/components/settings/SyncEncryptionSettings";

describe("FEAT-07: SyncEncryptionSettings", () => {
  it("requires 8+ characters and saves the passphrase", () => {
    const onSave = vi.fn();
    render(<SyncEncryptionSettings onSave={onSave} />);
    const input = screen.getByLabelText("settings.syncEncryption.passphrase");
    const save = screen.getByRole("button", { name: "common.save" });

    fireEvent.change(input, { target: { value: "short" } });
    expect((save as HTMLButtonElement).disabled).toBe(true);

    fireEvent.change(input, { target: { value: "long enough" } });
    fireEvent.click(save);
    expect(onSave).toHaveBeenCalledWith("long enough");
  });

  it("clearing the passphrase turns encryption off", () => {
    const onSave = vi.fn();
    render(<SyncEncryptionSettings value="existing-pass" onSave={onSave} />);
    expect(screen.getByTestId("sync-encryption-status").textContent).toBe(
      "settings.syncEncryption.on",
    );
    fireEvent.change(
      screen.getByLabelText("settings.syncEncryption.passphrase"),
      { target: { value: "" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(onSave).toHaveBeenCalledWith(undefined);
  });
});
