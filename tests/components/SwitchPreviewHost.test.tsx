import { StrictMode } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/components/providers/SwitchPreviewDialog", () => ({
  default: ({
    providerName,
    onConfirm,
    onCancel,
  }: {
    providerName: string;
    onConfirm: () => void;
    onCancel: () => void;
  }) => (
    <div role="dialog" aria-label={providerName}>
      <button onClick={onConfirm}>confirm</button>
      <button onClick={onCancel}>cancel</button>
    </div>
  ),
}));

import { SwitchPreviewHost } from "@/components/providers/SwitchPreviewHost";
import { confirmSwitch } from "@/lib/switchPreviewGate";

const ask = (id: string) => confirmSwitch("always", "claude", id, id);

describe("switch preview host always resolves (CCS-1035)", () => {
  it("unmounting the host resolves the open request with false", async () => {
    const view = render(<SwitchPreviewHost />);
    let result: Promise<boolean> | undefined;
    await act(async () => {
      result = ask("a");
    });
    expect(await screen.findByRole("dialog", { name: "a" })).toBeVisible();
    view.unmount();
    await expect(result).resolves.toBe(false);
  });

  it("under StrictMode a superseded request resolves once, the new one on confirm", async () => {
    render(
      <StrictMode>
        <SwitchPreviewHost />
      </StrictMode>,
    );
    const settled: Array<[string, boolean]> = [];
    await act(async () => {
      void ask("first").then((v) => settled.push(["first", v]));
    });
    await act(async () => {
      void ask("second").then((v) => settled.push(["second", v]));
    });
    expect(settled).toEqual([["first", false]]);

    fireEvent.click(await screen.findByRole("button", { name: "confirm" }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(settled).toEqual([
      ["first", false],
      ["second", true],
    ]);
  });
});
