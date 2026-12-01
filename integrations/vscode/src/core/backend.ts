/**
 * Talk to CC Switch through the local API, or through `cc-switch-cli` when
 * the API token lives in the OS keychain (the CLI can read it, the
 * extension cannot) or the app is not running.
 */
import { execFile } from "node:child_process";
import { isKeychainRef, readDiscovery, type Discovery } from "./discovery";
import { subscribe, withConnection, type ApiEvent, type Subscription } from "./rpc";

export interface ProviderEntry {
  id: string;
  name: string;
  category?: string | null;
  current: boolean;
}

export interface ProviderList {
  app: string;
  current: string;
  providers: ProviderEntry[];
}

export interface SwitchResult {
  app: string;
  providerId: string;
  providerName: string;
  warnings: string[];
}

/** `usage.today` (the fields the extension shows). */
export interface UsageToday {
  totalRequests: number;
  /** Decimal string (USD). */
  totalCost: string;
}

export interface BudgetStatus {
  budget: { id: string; name: string; amountUsd: number; enabled?: boolean };
  spentUsd: number;
  percent: number;
  exceeded: boolean;
}

export interface McpServerEntry {
  id: string;
  name: string;
  description?: string | null;
  transport: string;
  apps: Record<string, boolean>;
}

export interface McpToggleResult {
  serverId: string;
  serverName: string;
  app: string;
  enabled: boolean;
}

export interface ProjectPin {
  app: string;
  provider: string;
  mode?: string | null;
}

export interface PinResult {
  app: string;
  provider: string;
  mode: string;
  files: string[];
  warnings: string[];
  hint?: string | null;
}

/** Events the extension reacts to (protocol 2). */
export const WATCHED_EVENTS = [
  "provider-switched",
  "usage-log-recorded",
  "budget-threshold",
  "mcp-toggled",
] as const;

export interface Backend {
  /** How the extension talks to CC Switch (shown in the tooltip). */
  readonly kind: "api" | "cli";
  listProviders(app: string): Promise<ProviderList>;
  switchProvider(app: string, provider: string): Promise<SwitchResult>;
  usageToday(): Promise<UsageToday>;
  budgets(): Promise<BudgetStatus[]>;
  listMcp(): Promise<McpServerEntry[]>;
  toggleMcp(server: string, app: string, enabled: boolean): Promise<McpToggleResult>;
  listPins(dir: string): Promise<ProjectPin[]>;
  pin(dir: string, app: string, provider: string): Promise<PinResult>;
  unpin(dir: string, app: string): Promise<void>;
  /** Pushed events; `null` when the backend cannot subscribe (CLI: poll). */
  subscribe(
    onEvent: (e: ApiEvent) => void,
    onClose: (e: Error) => void,
  ): Promise<Subscription | null>;
}

export class ApiBackend implements Backend {
  readonly kind = "api" as const;
  constructor(private readonly discovery: Discovery) {}

  private call<T>(method: string, params: object = {}): Promise<T> {
    return withConnection(
      this.discovery.endpoint,
      this.discovery.token,
      async (call) => (await call(method, params)) as T,
    );
  }

  listProviders(app: string): Promise<ProviderList> {
    return this.call("providers.list", { app });
  }

  switchProvider(app: string, provider: string): Promise<SwitchResult> {
    return this.call("providers.switch", { app, provider });
  }

  usageToday(): Promise<UsageToday> {
    return this.call("usage.today");
  }

  async budgets(): Promise<BudgetStatus[]> {
    return (await this.call<{ budgets: BudgetStatus[] }>("budgets.list")).budgets;
  }

  async listMcp(): Promise<McpServerEntry[]> {
    return (await this.call<{ servers: McpServerEntry[] }>("mcp.list")).servers;
  }

  toggleMcp(server: string, app: string, enabled: boolean): Promise<McpToggleResult> {
    return this.call("mcp.toggle", { server, app, enabled });
  }

  async listPins(dir: string): Promise<ProjectPin[]> {
    return (await this.call<{ pins: ProjectPin[] }>("pins.list", { dir })).pins;
  }

  pin(dir: string, app: string, provider: string): Promise<PinResult> {
    return this.call("pins.set", { dir, app, provider });
  }

  async unpin(dir: string, app: string): Promise<void> {
    await this.call("pins.remove", { dir, app });
  }

  async subscribe(
    onEvent: (e: ApiEvent) => void,
    onClose: (e: Error) => void,
  ): Promise<Subscription | null> {
    return subscribe(
      this.discovery.endpoint,
      this.discovery.token,
      [...WATCHED_EVENTS],
      onEvent,
      { onClose },
    );
  }
}

export type ExecFn = (
  file: string,
  args: string[],
) => Promise<{ stdout: string; stderr: string }>;

const defaultExec: ExecFn = (file, args) =>
  new Promise((resolve, reject) => {
    execFile(
      file,
      args,
      { timeout: 15000, windowsHide: true, maxBuffer: 4 * 1024 * 1024 },
      (error, stdout, stderr) => {
        if (error) {
          const detail = String(stderr || "").trim();
          reject(new Error(detail || error.message));
        } else {
          resolve({ stdout: String(stdout), stderr: String(stderr) });
        }
      },
    );
  });

export class CliBackend implements Backend {
  readonly kind = "cli" as const;
  constructor(
    private readonly cliPath: string,
    private readonly exec: ExecFn = defaultExec,
  ) {}

  private async json<T>(args: string[]): Promise<T> {
    const { stdout } = await this.exec(this.cliPath, ["--json", ...args]);
    return JSON.parse(stdout) as T;
  }

  async listProviders(app: string): Promise<ProviderList> {
    // `list <APP>` prints an array with one providers.list result.
    const result = await this.json<ProviderList[] | ProviderList>(["list", app]);
    const list = Array.isArray(result) ? result[0] : result;
    if (!list) throw new Error(`no providers for ${app}`);
    return list;
  }

  // `--yes` on mutations: no terminal confirmation (the quick pick or the
  // checkbox is the confirmation).
  switchProvider(app: string, provider: string): Promise<SwitchResult> {
    return this.json(["--yes", "switch", app, provider]);
  }

  usageToday(): Promise<UsageToday> {
    return this.json(["usage", "today"]);
  }

  async budgets(): Promise<BudgetStatus[]> {
    return (await this.json<{ budgets: BudgetStatus[] }>(["budgets"])).budgets;
  }

  async listMcp(): Promise<McpServerEntry[]> {
    return (await this.json<{ servers: McpServerEntry[] }>(["mcp", "list"])).servers;
  }

  toggleMcp(server: string, app: string, enabled: boolean): Promise<McpToggleResult> {
    return this.json(["--yes", "mcp", enabled ? "enable" : "disable", server, app]);
  }

  async listPins(dir: string): Promise<ProjectPin[]> {
    return (await this.json<{ pins: ProjectPin[] }>(["pin", "list", "--dir", dir])).pins;
  }

  pin(dir: string, app: string, provider: string): Promise<PinResult> {
    return this.json(["--yes", "pin", "set", app, provider, "--dir", dir]);
  }

  async unpin(dir: string, app: string): Promise<void> {
    await this.json(["--yes", "pin", "remove", app, "--dir", dir]);
  }

  async subscribe(): Promise<Subscription | null> {
    return null;
  }
}

export interface BackendOptions {
  dataDir?: string;
  cliPath: string;
  exec?: ExecFn;
}

/** API when the discovery file has a plain token, else the CLI. */
export function createBackend(options: BackendOptions): Backend {
  const discovery = readDiscovery(options.dataDir);
  if (discovery && !isKeychainRef(discovery.token)) {
    return new ApiBackend(discovery);
  }
  return new CliBackend(options.cliPath, options.exec);
}
