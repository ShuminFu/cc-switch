/**
 * Header actions on lazily loaded panels (e2e finding): "Add MCP" clicked
 * before the MCP panel's chunk has loaded used to do nothing.
 */
import {
  forwardRef,
  lazy,
  Suspense,
  useImperativeHandle,
  useState,
  type ComponentType,
} from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  QUEUED_ACTION_TTL_MS,
  createQueuedHandleRef,
} from "@/lib/queuedHandleRef";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";

const FakeMcpPanel = forwardRef<UnifiedMcpPanelHandle>((_props, ref) => {
  const [form, setForm] = useState<string | null>(null);
  useImperativeHandle(ref, () => ({
    openAdd: () => setForm("add"),
    openImport: () => setForm("import"),
  }));
  return <div data-testid="panel">{form ? `form:${form}` : "list"}</div>;
});
FakeMcpPanel.displayName = "FakeMcpPanel";

/** A lazily loaded panel whose chunk resolves when `load()` is called. */
function deferredPanel() {
  let load!: () => void;
  const ready = new Promise<{ default: ComponentType<object> }>((resolve) => {
    load = () => resolve({ default: FakeMcpPanel as ComponentType<object> });
  });
  return { LazyPanel: lazy(() => ready), load };
}

function Screen({
  panelRef,
  LazyPanel,
}: {
  panelRef: ReturnType<typeof createQueuedHandleRef<UnifiedMcpPanelHandle>>;
  LazyPanel: ComponentType<{ ref: typeof panelRef }>;
}) {
  return (
    <>
      <button onClick={() => panelRef.current?.openAdd()}>Add MCP</button>
      <Suspense fallback={<div>loading</div>}>
        <LazyPanel ref={panelRef} />
      </Suspense>
    </>
  );
}

describe("createQueuedHandleRef", () => {
  it("replays a click made before the lazy panel mounted", async () => {
    const panelRef = createQueuedHandleRef<UnifiedMcpPanelHandle>([
      "openAdd",
      "openImport",
    ]);
    const { LazyPanel, load } = deferredPanel();
    render(<Screen panelRef={panelRef} LazyPanel={LazyPanel} />);

    expect(screen.getByText("loading")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add MCP" }));

    await act(async () => load());
    expect(await screen.findByText("form:add")).toBeInTheDocument();
  });

  it("forwards directly once mounted", async () => {
    const panelRef = createQueuedHandleRef<UnifiedMcpPanelHandle>([
      "openAdd",
      "openImport",
    ]);
    const { LazyPanel, load } = deferredPanel();
    render(<Screen panelRef={panelRef} LazyPanel={LazyPanel} />);
    await act(async () => load());
    expect(await screen.findByText("list")).toBeInTheDocument();

    act(() => panelRef.current?.openImport());
    expect(screen.getByText("form:import")).toBeInTheDocument();
  });

  it("drops queued calls that are too old to replay", async () => {
    let now = 0;
    const panelRef = createQueuedHandleRef<UnifiedMcpPanelHandle>(
      ["openAdd", "openImport"],
      () => now,
    );
    const handle = { openAdd: vi.fn(), openImport: vi.fn() };
    panelRef.current?.openAdd();
    now += QUEUED_ACTION_TTL_MS + 1;
    panelRef.current?.openImport();

    (panelRef as { current: UnifiedMcpPanelHandle | null }).current = handle;
    await Promise.resolve();
    expect(handle.openAdd).not.toHaveBeenCalled();
    expect(handle.openImport).toHaveBeenCalledTimes(1);

    // Unmounted again: calls queue instead of reaching the old handle.
    (panelRef as { current: UnifiedMcpPanelHandle | null }).current = null;
    panelRef.current?.openAdd();
    expect(handle.openAdd).not.toHaveBeenCalled();
  });
});
