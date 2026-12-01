/**
 * AX-04: long lists are virtualized. 5,000 sessions and 500 providers
 * mount only the rows near the viewport, render within the budget, keep a
 * cheap scroll step, and stay keyboard operable.
 */
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import {
  KeyboardSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import { sortableKeyboardCoordinates, useSortable } from "@dnd-kit/sortable";
import type { Provider, SessionMeta } from "@/types";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionList } from "@/components/sessions/SessionList";
import {
  VIRTUALIZE_AFTER,
  flattenSessions,
} from "@/components/sessions/sessionRows";
import { groupSessionsByProviderAndDirectory } from "@/components/sessions/utils";
import { SortableProviderStack } from "@/components/providers/SortableProviderStack";
import { expectNoSeriousA11yViolations } from "../utils/axe";

// Layout for jsdom: an 800 px viewport, and rows placed where the
// virtualizer's transform puts them (100 px tall).
const height = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "offsetHeight",
);
const width = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "offsetWidth",
);
const rect = Element.prototype.getBoundingClientRect;
beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
    configurable: true,
    get: () => 800,
  });
  Object.defineProperty(HTMLElement.prototype, "offsetWidth", {
    configurable: true,
    get: () => 800,
  });
  Element.prototype.getBoundingClientRect = function () {
    const host = (this as HTMLElement).closest?.(
      "[data-index]",
    ) as HTMLElement | null;
    const top = host
      ? Number(
          /translateY\((-?[\d.]+)px\)/.exec(host.style.transform)?.[1] ?? 0,
        )
      : 0;
    const h = host ? 100 : 800;
    return {
      x: 0,
      y: top,
      top,
      left: 0,
      right: 800,
      bottom: top + h,
      width: 800,
      height: h,
      toJSON: () => ({}),
    } as DOMRect;
  };
});
afterAll(() => {
  if (height)
    Object.defineProperty(HTMLElement.prototype, "offsetHeight", height);
  if (width) Object.defineProperty(HTMLElement.prototype, "offsetWidth", width);
  Element.prototype.getBoundingClientRect = rect;
});

function sessions(n: number): SessionMeta[] {
  return Array.from({ length: n }, (_, i) => ({
    providerId: i % 2 ? "codex" : "claude",
    sessionId: `s${i}`,
    title: `Session ${i}`,
    projectDir: `/work/project-${i % 25}`,
    createdAt: 1_700_000_000_000 - i * 1000,
    lastActiveAt: 1_700_000_000_000 - i * 1000,
    sourcePath: `/tmp/s${i}.jsonl`,
  }));
}

function renderSessions(list: SessionMeta[], mode: "flat" | "grouped") {
  const groups = groupSessionsByProviderAndDirectory(list, "unknown");
  const expandedProviders = new Set(groups.map((g) => g.providerId));
  const expandedDirs = new Set(
    groups.flatMap((g) => g.directories.map((d) => d.key)),
  );
  const onSelect = vi.fn();
  const started = performance.now();
  render(
    <TooltipProvider>
      <div style={{ height: 800 }}>
        <SessionList
          isLoading={false}
          filteredSessions={list}
          groupedSessions={groups}
          listViewMode={mode}
          expandedProviderGroups={expandedProviders}
          expandedDirectoryGroups={expandedDirs}
          toggleProviderGroup={vi.fn()}
          toggleDirectoryGroup={vi.fn()}
          selectedKey={null}
          setSelectedKey={onSelect}
          selectionMode={false}
          search=""
          selectedSessionKeys={new Set()}
          toggleSessionChecked={vi.fn()}
          toggleSessionGroupChecked={vi.fn()}
        />
      </div>
    </TooltipProvider>,
  );
  return { elapsed: performance.now() - started, onSelect };
}

describe("AX-04 session list", () => {
  it("flattens groups into header and session rows", () => {
    const list = sessions(6);
    const groups = groupSessionsByProviderAndDirectory(list, "unknown");
    const rows = flattenSessions(
      "grouped",
      list,
      groups,
      new Set(["claude"]),
      new Set(groups[0].directories.map((d) => d.key)),
    );
    expect(rows[0].kind).toBe("provider");
    expect(rows.filter((r) => r.kind === "session")).toHaveLength(3);
    // The collapsed provider contributes its header only.
    expect(rows.filter((r) => r.kind === "provider")).toHaveLength(2);
  });

  it.each(["flat", "grouped"] as const)(
    "renders 5,000 sessions (%s) virtualized within the budget",
    async (mode) => {
      const { elapsed, onSelect } = renderSessions(sessions(5000), mode);
      const list = screen.getByTestId("session-list");
      expect(list.querySelector("[data-virtualized]")).not.toBeNull();
      const mounted = () => list.querySelectorAll("[data-index]").length;
      expect(mounted()).toBeGreaterThan(5);
      expect(mounted()).toBeLessThan(60);
      // jsdom sanity bound; the 300 ms budget is measured in Chrome
      // (scripts/bench-virtual-lists.mjs, docs/dev/performance.md).
      expect(elapsed).toBeLessThan(1500);

      // A scroll jump re-renders only the new window. Frame rates are
      // measured in Chrome (scripts/bench-virtual-lists.mjs); jsdom only
      // checks that a step stays far below a full render.
      act(() => {
        list.scrollTop = 120_000;
        fireEvent.scroll(list);
      });
      expect(mounted()).toBeLessThan(60);
      expect(
        [...list.querySelectorAll<HTMLElement>("[data-index]")].some(
          (el) => Number(el.dataset.index) > 1000,
        ),
      ).toBe(true);

      // Rows stay buttons: keyboard users can reach and open them.
      const firstButton = list.querySelector<HTMLButtonElement>(
        "[data-index] button",
      )!;
      firstButton.focus();
      expect(document.activeElement).toBe(firstButton);
      fireEvent.click(firstButton);
      if (mode === "flat") expect(onSelect).toHaveBeenCalled();
      await expectNoSeriousA11yViolations();
    },
  );

  it(`does not virtualize ${VIRTUALIZE_AFTER} rows or fewer`, () => {
    renderSessions(sessions(20), "flat");
    const list = screen.getByTestId("session-list");
    expect(list.querySelector("[data-virtualized]")).toBeNull();
    expect(screen.getAllByText(/Session \d+/)).toHaveLength(20);
  });
});

function providers(n: number): Provider[] {
  return Array.from({ length: n }, (_, i) => ({
    id: `p${i}`,
    name: `Provider ${i}`,
    settingsConfig: {},
    sortIndex: i,
  }));
}

function Card({ provider }: { provider: Provider }) {
  const { attributes, listeners, setNodeRef } = useSortable({
    id: provider.id,
  });
  return (
    <div
      ref={setNodeRef}
      {...attributes}
      {...listeners}
      data-testid={`card-${provider.id}`}
    >
      {provider.name}
    </div>
  );
}

function Stack({
  list,
  onDragEnd,
}: {
  list: Provider[];
  onDragEnd: (e: DragEndEvent) => void;
}) {
  const sensors = useSensors(
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );
  return (
    <main style={{ overflowY: "auto", height: 800 }}>
      <SortableProviderStack
        providers={list}
        sensors={sensors}
        onDragEnd={onDragEnd}
        renderCard={(p) => <Card provider={p} />}
      />
    </main>
  );
}

describe("AX-04 provider list", () => {
  it("renders 500 providers virtualized and keeps keyboard sorting", async () => {
    const onDragEnd = vi.fn();
    const started = performance.now();
    render(<Stack list={providers(500)} onDragEnd={onDragEnd} />);
    const elapsed = performance.now() - started;
    expect(elapsed).toBeLessThan(1500);
    const mounted = document.querySelectorAll("[data-index]").length;
    expect(mounted).toBeGreaterThan(3);
    expect(mounted).toBeLessThan(40);

    // dnd-kit keyboard sorting: pick up the first card, move it down, drop.
    const first = screen.getByTestId("card-p0");
    first.focus();
    // The sensor attaches its key listener on the next tick.
    const tick = () => act(() => new Promise((r) => setTimeout(r, 0)));
    await act(async () => {
      fireEvent.keyDown(first, { code: "Space" });
    });
    await tick();
    await act(async () => {
      fireEvent.keyDown(document, { code: "ArrowDown" });
    });
    await tick();
    await act(async () => {
      fireEvent.keyDown(document, { code: "Space" });
    });
    expect(onDragEnd).toHaveBeenCalledTimes(1);
    const event = onDragEnd.mock.calls[0][0] as DragEndEvent;
    expect(event.active.id).toBe("p0");
    expect(event.over?.id).toBe("p1");
    await expectNoSeriousA11yViolations();
  });
});
