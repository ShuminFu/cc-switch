/**
 * Read and switch providers through the local API, or through
 * `cc-switch-cli` when the API token lives in the OS keychain (the CLI can
 * read it, the extension cannot) or the app is not running.
 */
import { execFile } from "node:child_process";
import { isKeychainRef, readDiscovery, type Discovery } from "./discovery";
import { withConnection } from "./rpc";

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

export interface Backend {
  /** How the extension talks to CC Switch (shown in the tooltip). */
  readonly kind: "api" | "cli";
  listProviders(app: string): Promise<ProviderList>;
  switchProvider(app: string, provider: string): Promise<SwitchResult>;
}

export class ApiBackend implements Backend {
  readonly kind = "api" as const;
  constructor(private readonly discovery: Discovery) {}

  private call<T>(method: string, params: object): Promise<T> {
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

  switchProvider(app: string, provider: string): Promise<SwitchResult> {
    // `--yes`: no terminal confirmation (the quick pick is the confirmation).
    return this.json(["--yes", "switch", app, provider]);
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
