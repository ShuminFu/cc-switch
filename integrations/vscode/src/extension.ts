/**
 * CC Switch for VS Code (PL-03): status bar with the current provider per
 * app and a quick pick to switch, talking to the running app over its
 * local API (PL-02), or through cc-switch-cli. The extension never stores
 * or logs the API token and never sees provider API keys.
 */
import * as vscode from "vscode";
import { createBackend, type Backend, type ProviderList } from "./core/backend";
import {
  appLabel,
  providerItems,
  statusText,
  tooltipText,
  type PickItem,
} from "./core/format";

interface Settings {
  apps: string[];
  dataDir: string;
  cliPath: string;
  refreshIntervalSeconds: number;
}

function settings(): Settings {
  const c = vscode.workspace.getConfiguration("ccSwitch");
  return {
    apps: c.get<string[]>("apps", ["claude", "codex", "gemini"]),
    dataDir: c.get<string>("dataDir", ""),
    cliPath: c.get<string>("cliPath", "cc-switch-cli"),
    refreshIntervalSeconds: Math.max(5, c.get<number>("refreshIntervalSeconds", 30)),
  };
}

function backend(): Backend {
  const s = settings();
  return createBackend({ dataDir: s.dataDir, cliPath: s.cliPath });
}

async function loadAll(b: Backend, apps: string[]): Promise<ProviderList[]> {
  const results = await Promise.allSettled(apps.map((a) => b.listProviders(a)));
  return results
    .filter((r): r is PromiseFulfilledResult<ProviderList> => r.status === "fulfilled")
    .map((r) => r.value);
}

export function activate(context: vscode.ExtensionContext): void {
  const item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  item.command = "ccSwitch.switchProvider";
  item.text = "$(arrow-swap) CC Switch";
  item.show();
  context.subscriptions.push(item);

  let refreshing = false;
  const refresh = async () => {
    if (refreshing) return;
    refreshing = true;
    try {
      const b = backend();
      const lists = await loadAll(b, settings().apps);
      if (lists.length === 0) {
        item.text = "$(arrow-swap) CC Switch";
        item.tooltip = "CC Switch is not reachable. Start the app or install cc-switch-cli.";
      } else {
        item.text = `$(arrow-swap) ${statusText(lists)}`;
        item.tooltip = tooltipText(lists, b.kind);
      }
    } finally {
      refreshing = false;
    }
  };

  const switchProvider = async () => {
    const b = backend();
    const apps = settings().apps;
    let app = apps[0];
    if (apps.length > 1) {
      const pickedApp = await vscode.window.showQuickPick(
        apps.map((a): PickItem => ({ label: appLabel(a), value: a })),
        { placeHolder: "Which app?" },
      );
      if (!pickedApp) return;
      app = pickedApp.value;
    }
    if (!app) return;
    let list: ProviderList;
    try {
      list = await b.listProviders(app);
    } catch (e) {
      void vscode.window.showErrorMessage(`CC Switch: ${String((e as Error).message ?? e)}`);
      return;
    }
    const picked = await vscode.window.showQuickPick(providerItems(list), {
      placeHolder: `Switch ${appLabel(app)} to…`,
    });
    if (!picked || picked.picked) return;
    try {
      const result = await b.switchProvider(app, picked.value);
      const warn = result.warnings?.length ? ` (${result.warnings.join("; ")})` : "";
      void vscode.window.showInformationMessage(
        `CC Switch: ${appLabel(app)} now uses ${result.providerName}${warn}`,
      );
    } catch (e) {
      void vscode.window.showErrorMessage(`CC Switch: ${String((e as Error).message ?? e)}`);
    }
    await refresh();
  };

  context.subscriptions.push(
    vscode.commands.registerCommand("ccSwitch.switchProvider", switchProvider),
    vscode.commands.registerCommand("ccSwitch.refresh", refresh),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("ccSwitch")) void refresh();
    }),
  );

  const timer = setInterval(
    () => void refresh(),
    settings().refreshIntervalSeconds * 1000,
  );
  context.subscriptions.push({ dispose: () => clearInterval(timer) });
  void refresh();
}

export function deactivate(): void {}
