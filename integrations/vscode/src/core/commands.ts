/**
 * The extension's commands and status bar logic, without a `vscode`
 * dependency so `npm test` can run them against a fake local API. The
 * extension supplies a {@link Ui} backed by quick picks and messages.
 */
import type { Backend, ProviderList } from "./backend";
import type { Subscription } from "./rpc";
import {
  appLabel,
  providerItems,
  spendTooltip,
  statusLine,
  tooltipText,
  type PickItem,
  type Spend,
} from "./format";

export interface Ui {
  pick(items: PickItem[], placeHolder: string): Promise<PickItem | undefined>;
  info(message: string): void;
  error(message: string): void;
}

/** Apps whose provider can be pinned per project (AG-01). */
export const PIN_APPS = ["claude", "codex", "gemini"];

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

async function pickApp(ui: Ui, apps: string[], placeHolder: string): Promise<string | undefined> {
  if (apps.length <= 1) return apps[0];
  const picked = await ui.pick(
    apps.map((a): PickItem => ({ label: appLabel(a), value: a })),
    placeHolder,
  );
  return picked?.value;
}

async function pickProvider(
  b: Backend,
  ui: Ui,
  app: string,
  placeHolder: string,
): Promise<{ list: ProviderList; item: PickItem } | undefined> {
  let list: ProviderList;
  try {
    list = await b.listProviders(app);
  } catch (e) {
    ui.error(`CC Switch: ${message(e)}`);
    return undefined;
  }
  const item = await ui.pick(providerItems(list), placeHolder);
  return item ? { list, item } : undefined;
}

/** `ccSwitch.switchProvider`. Returns whether something changed. */
export async function switchProvider(b: Backend, ui: Ui, apps: string[]): Promise<boolean> {
  const app = await pickApp(ui, apps, "Which app?");
  if (!app) return false;
  const picked = await pickProvider(b, ui, app, `Switch ${appLabel(app)} to…`);
  if (!picked || picked.item.picked) return false;
  try {
    const result = await b.switchProvider(app, picked.item.value);
    const warn = result.warnings?.length ? ` (${result.warnings.join("; ")})` : "";
    ui.info(`CC Switch: ${appLabel(app)} now uses ${result.providerName}${warn}`);
    return true;
  } catch (e) {
    ui.error(`CC Switch: ${message(e)}`);
    return false;
  }
}

/** `ccSwitch.pinProvider`: pin a provider for the workspace folder. */
export async function pinProvider(b: Backend, ui: Ui, dir: string | undefined): Promise<boolean> {
  if (!dir) {
    ui.error("CC Switch: open a folder to pin a provider for it.");
    return false;
  }
  const app = await pickApp(ui, PIN_APPS, "Pin a provider for which app?");
  if (!app) return false;
  const picked = await pickProvider(
    b,
    ui,
    app,
    `Provider for ${appLabel(app)} in this workspace (global choice unchanged)`,
  );
  if (!picked) return false;
  try {
    const result = await b.pin(dir, app, picked.item.value);
    const extra = [...(result.warnings ?? []), ...(result.hint ? [result.hint] : [])];
    ui.info(
      `CC Switch: ${appLabel(app)} uses ${result.provider} in this workspace${extra.length ? ` (${extra.join("; ")})` : ""}`,
    );
    return true;
  } catch (e) {
    ui.error(`CC Switch: ${message(e)}`);
    return false;
  }
}

/** `ccSwitch.unpinProvider`: remove one of the workspace's pins. */
export async function unpinProvider(b: Backend, ui: Ui, dir: string | undefined): Promise<boolean> {
  if (!dir) {
    ui.error("CC Switch: open a folder first.");
    return false;
  }
  try {
    const pins = await b.listPins(dir);
    if (pins.length === 0) {
      ui.info("CC Switch: no provider is pinned in this workspace.");
      return false;
    }
    const picked = await ui.pick(
      pins.map((p) => ({
        label: `${appLabel(p.app)}: ${p.provider}`,
        description: p.mode ?? "not applied on this device",
        value: p.app,
      })),
      "Remove which pin?",
    );
    if (!picked) return false;
    await b.unpin(dir, picked.value);
    ui.info(`CC Switch: removed the ${appLabel(picked.value)} pin`);
    return true;
  } catch (e) {
    ui.error(`CC Switch: ${message(e)}`);
    return false;
  }
}

/** MCP tree checkbox (or context menu) toggle. */
export async function toggleMcp(
  b: Backend,
  ui: Ui,
  server: string,
  app: string,
  enabled: boolean,
): Promise<boolean> {
  try {
    const result = await b.toggleMcp(server, app, enabled);
    ui.info(
      `CC Switch: ${result.serverName} ${result.enabled ? "enabled" : "disabled"} for ${appLabel(app)}`,
    );
    return true;
  } catch (e) {
    ui.error(`CC Switch: ${message(e)}`);
    return false;
  }
}

export interface StatusSink {
  set(text: string, tooltip: string): void;
}

async function settle<T>(p: Promise<T>): Promise<T | undefined> {
  try {
    return await p;
  } catch {
    return undefined;
  }
}

/**
 * The status bar: current providers, today's spend and the nearest budget.
 * With the local API it subscribes to events and refreshes when one
 * arrives; otherwise (CLI) the extension polls {@link refresh}.
 */
export class StatusController {
  private subscription: Subscription | null = null;
  private refreshing: Promise<void> | null = null;
  private again = false;
  private disposed = false;

  constructor(
    private readonly backend: () => Backend,
    private readonly apps: () => string[],
    private readonly sink: StatusSink,
    /** Called for `mcp-toggled` (refresh the MCP tree). */
    private readonly onMcpChanged: () => void = () => {},
  ) {}

  /** Re-read everything; concurrent calls are coalesced. */
  refresh(): Promise<void> {
    if (this.refreshing) {
      this.again = true;
      return this.refreshing;
    }
    this.refreshing = (async () => {
      do {
        this.again = false;
        await this.load();
      } while (this.again && !this.disposed);
    })().finally(() => {
      this.refreshing = null;
    });
    return this.refreshing;
  }

  private async load(): Promise<void> {
    const b = this.backend();
    const [lists, usage, budgets] = await Promise.all([
      Promise.allSettled(this.apps().map((a) => b.listProviders(a))),
      settle(b.usageToday()),
      settle(b.budgets()),
    ]);
    const ok = lists
      .filter((r): r is PromiseFulfilledResult<ProviderList> => r.status === "fulfilled")
      .map((r) => r.value);
    if (this.disposed) return;
    if (ok.length === 0 && !usage) {
      this.sink.set(
        "$(arrow-swap) CC Switch",
        "CC Switch is not reachable. Start the app or install cc-switch-cli.",
      );
      return;
    }
    const spend: Spend = { usage, budgets };
    const tooltip = [...spendTooltip(spend), ...(usage ? [""] : []), tooltipText(ok, b.kind)];
    if (this.subscription) tooltip.push("Live updates on");
    this.sink.set(`$(arrow-swap) ${statusLine(ok, spend)}`, tooltip.join("\n"));
  }

  /**
   * Subscribe to pushed events (API backend). Returns whether a
   * subscription is active; when it ends, `onLost` is called so the
   * extension can retry later.
   */
  async subscribe(onLost: () => void = () => {}): Promise<boolean> {
    this.subscription?.close();
    this.subscription = null;
    try {
      this.subscription = await this.backend().subscribe(
        (e) => {
          if (e.event === "mcp-toggled") this.onMcpChanged();
          void this.refresh();
        },
        () => {
          this.subscription = null;
          if (!this.disposed) onLost();
        },
      );
    } catch {
      this.subscription = null;
    }
    return this.subscription !== null;
  }

  get live(): boolean {
    return this.subscription !== null;
  }

  dispose(): void {
    this.disposed = true;
    this.subscription?.close();
    this.subscription = null;
  }
}
