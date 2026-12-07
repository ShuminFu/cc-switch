import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useFormDirtyReporter } from "@/components/providers/forms/hooks/useFormDirtyReporter";

function setup(initial = "a") {
  const onDirtyChange = vi.fn();
  const hook = renderHook(
    ({ snapshot }: { snapshot: string }) =>
      useFormDirtyReporter(snapshot, onDirtyChange),
    { initialProps: { snapshot: initial } },
  );
  const interact = () => act(() => hook.result.current.onInteractCapture());
  const change = (snapshot: string) => hook.rerender({ snapshot });
  return { hook, onDirtyChange, interact, change };
}

describe("useFormDirtyReporter", () => {
  it("no report before interaction", () => {
    const { onDirtyChange, change } = setup();
    // Init effects (live config, snippet merges) change the snapshot
    change("b");
    change("c");
    expect(onDirtyChange).not.toHaveBeenCalled();
  });

  it("dirty after change following interaction", () => {
    const { onDirtyChange, interact, change } = setup();
    interact();
    expect(onDirtyChange).not.toHaveBeenCalled();
    change("b");
    expect(onDirtyChange).toHaveBeenLastCalledWith(true);
    // Further edits do not re-report the same state
    change("c");
    expect(onDirtyChange).toHaveBeenCalledTimes(1);
  });

  it("baseline is the snapshot from before the interaction", () => {
    const { onDirtyChange, interact, change } = setup();
    change("after-init");
    interact();
    change("edited");
    expect(onDirtyChange).toHaveBeenLastCalledWith(true);
    change("after-init");
    expect(onDirtyChange).toHaveBeenLastCalledWith(false);
  });

  it("revert reports clean", () => {
    const { onDirtyChange, interact, change } = setup();
    interact();
    change("b");
    change("a");
    expect(onDirtyChange.mock.calls).toEqual([[true], [false]]);
  });

  it("later interactions keep the first baseline", () => {
    const { onDirtyChange, interact, change } = setup();
    interact();
    change("b");
    interact();
    change("a");
    expect(onDirtyChange).toHaveBeenLastCalledWith(false);
  });

  it("resetBaseline waits for the next interaction", () => {
    const { hook, onDirtyChange, interact, change } = setup();
    interact();
    change("b");
    expect(onDirtyChange).toHaveBeenLastCalledWith(true);

    act(() => hook.result.current.resetBaseline());
    expect(onDirtyChange).toHaveBeenLastCalledWith(false);

    // Changes before the next interaction (e.g. a preset applying) are clean
    change("preset");
    expect(onDirtyChange).toHaveBeenCalledTimes(2);

    interact();
    change("preset-edited");
    expect(onDirtyChange).toHaveBeenLastCalledWith(true);
    change("preset");
    expect(onDirtyChange).toHaveBeenLastCalledWith(false);
  });

  it("reports false on unmount", () => {
    const { hook, onDirtyChange, interact, change } = setup();
    interact();
    change("b");
    expect(onDirtyChange).toHaveBeenLastCalledWith(true);
    hook.unmount();
    expect(onDirtyChange).toHaveBeenLastCalledWith(false);
  });

  it("uses the latest onDirtyChange callback", () => {
    const first = vi.fn();
    const second = vi.fn();
    const hook = renderHook(
      ({ snapshot, cb }: { snapshot: string; cb: (d: boolean) => void }) =>
        useFormDirtyReporter(snapshot, cb),
      { initialProps: { snapshot: "a", cb: first } },
    );
    act(() => hook.result.current.onInteractCapture());
    hook.rerender({ snapshot: "a", cb: second });
    hook.rerender({ snapshot: "b", cb: second });
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith(true);
  });
});
