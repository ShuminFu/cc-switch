/**
 * AX-04 bench harness, run in real Chrome by scripts/bench-virtual-lists.mjs.
 * Renders 5,000 sessions (flat and grouped) and 500 provider cards with the
 * app's components, measures the first render (render + layout + paint)
 * and the frame times while scrolling, and leaves the result on
 * `window.__benchResult`.
 */
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import { sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import "@/index.css";
import type { Provider, SessionMeta } from "@/types";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionList } from "@/components/sessions/SessionList";
import { groupSessionsByProviderAndDirectory } from "@/components/sessions/utils";
import { SortableProviderStack } from "@/components/providers/SortableProviderStack";
import { SortableProviderCard } from "@/components/providers/SortableProviderCard";

interface Measurement {
  name: string;
  items: number;
  firstRenderMs: number;
  mountedRows: number;
  frames: number;
  avgFrameMs: number;
  p95FrameMs: number;
  fps: number;
}

declare global {
  interface Window {
    __benchResult?: Measurement[] | { error: string };
  }
}

const nextFrame = () =>
  new Promise<number>((resolve) => requestAnimationFrame(resolve));

function sessions(n: number): SessionMeta[] {
  return Array.from({ length: n }, (_, i) => ({
    providerId: i % 2 ? "codex" : "claude",
    sessionId: `s${i}`,
    title: `Session ${i}: refactor the billing module and fix flaky tests`,
    projectDir: `/work/project-${i % 25}`,
    createdAt: Date.now() - i * 60_000,
    lastActiveAt: Date.now() - i * 60_000,
    sourcePath: `/tmp/s${i}.jsonl`,
  }));
}

function providers(n: number): Provider[] {
  return Array.from({ length: n }, (_, i) => ({
    id: `p${i}`,
    name: `Provider ${i}`,
    settingsConfig: { env: { ANTHROPIC_BASE_URL: `https://relay-${i}.test` } },
    websiteUrl: `https://relay-${i}.test`,
    sortIndex: i,
  }));
}

function SessionsCase({ mode }: { mode: "flat" | "grouped" }) {
  const list = sessions(5000);
  const groups = groupSessionsByProviderAndDirectory(list, "unknown");
  return (
    <div style={{ height: 800, width: 360 }}>
      <SessionList
        isLoading={false}
        filteredSessions={list}
        groupedSessions={groups}
        listViewMode={mode}
        expandedProviderGroups={new Set(groups.map((g) => g.providerId))}
        expandedDirectoryGroups={
          new Set(groups.flatMap((g) => g.directories.map((d) => d.key)))
        }
        toggleProviderGroup={() => undefined}
        toggleDirectoryGroup={() => undefined}
        selectedKey={null}
        setSelectedKey={() => undefined}
        selectionMode={false}
        search=""
        selectedSessionKeys={new Set()}
        toggleSessionChecked={() => undefined}
        toggleSessionGroupChecked={() => undefined}
      />
    </div>
  );
}

function ProvidersCase() {
  const list = providers(500);
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 8 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );
  const noop = () => undefined;
  return (
    <main style={{ height: 800, width: 900, overflowY: "auto" }}>
      <SortableProviderStack
        providers={list}
        sensors={sensors}
        onDragEnd={noop}
        renderCard={(provider) => (
          <SortableProviderCard
            provider={provider}
            isCurrent={provider.id === "p0"}
            appId="claude"
            isInConfig
            isOmo={false}
            isOmoSlim={false}
            onSwitch={noop}
            onEdit={noop}
            onDelete={noop}
            onDuplicate={noop}
            onOpenWebsite={noop}
            onTest={noop}
            isTesting={false}
            isProxyRunning={false}
            isProxyTakeover={false}
            isAutoFailoverEnabled={false}
            isInFailoverQueue={false}
            onToggleFailover={noop}
          />
        )}
      />
    </main>
  );
}

async function measure(
  name: string,
  items: number,
  element: JSX.Element,
  scroller: (root: HTMLElement) => HTMLElement,
): Promise<Measurement> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, enabled: false } },
  });
  await nextFrame();
  const started = performance.now();
  flushSync(() =>
    root.render(
      <QueryClientProvider client={queryClient}>
        <TooltipProvider>{element}</TooltipProvider>
      </QueryClientProvider>,
    ),
  );
  // Until the first frame with the list is painted.
  await nextFrame();
  const firstRenderMs = performance.now() - started;
  // Measurements settle (virtualizer measures rows after mount).
  for (let i = 0; i < 5; i++) await nextFrame();

  const el = scroller(host);
  const frameTimes: number[] = [];
  let last = await nextFrame();
  for (let i = 0; i < 120; i++) {
    el.scrollTop += 300;
    const now = await nextFrame();
    frameTimes.push(now - last);
    last = now;
  }
  const mountedRows = host.querySelectorAll("[data-index]").length;
  root.unmount();
  host.remove();
  const sorted = [...frameTimes].sort((a, b) => a - b);
  const avg = frameTimes.reduce((a, b) => a + b, 0) / frameTimes.length;
  return {
    name,
    items,
    firstRenderMs: Math.round(firstRenderMs * 10) / 10,
    mountedRows,
    frames: frameTimes.length,
    avgFrameMs: Math.round(avg * 100) / 100,
    p95FrameMs:
      Math.round(sorted[Math.floor(sorted.length * 0.95)] * 100) / 100,
    fps: Math.round((1000 / avg) * 10) / 10,
  };
}

async function run() {
  const results: Measurement[] = [];
  const sessionScroller = (host: HTMLElement) =>
    host.querySelector<HTMLElement>('[data-testid="session-list"]')!;
  results.push(
    await measure(
      "sessions_flat",
      5000,
      <SessionsCase mode="flat" />,
      sessionScroller,
    ),
  );
  results.push(
    await measure(
      "sessions_grouped",
      5000,
      <SessionsCase mode="grouped" />,
      sessionScroller,
    ),
  );
  results.push(
    await measure(
      "providers",
      500,
      <ProvidersCase />,
      (host) => host.querySelector("main")!,
    ),
  );
  window.__benchResult = results;
}

run().catch((error: unknown) => {
  window.__benchResult = { error: String(error) };
});
