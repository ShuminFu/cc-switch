/**
 * CC Switch for VS Code (PL-03, EX-06): status bar with the current
 * provider per app, today's spend and the nearest budget (live through the
 * local API's `events.subscribe`), provider switching, a per-workspace
 * provider pin (AG-01) and an MCP tree with toggles. It talks to the
 * running app over its local API (PL-02), or through cc-switch-cli. The
 * extension never stores or logs the API token and never sees provider API
 * keys or MCP server specs.
 */
import * as vscode from "vscode";
import { createBackend, type Backend, type McpServerEntry } from "./core/backend";
import {
  pinProvider,
  StatusController,
  switchProvider,
  toggleMcp,
  unpinProvider,
  type Ui,
} from "./core/commands";
import { appLabel, mcpChildren, mcpServerDescription, type McpNode } from "./core/format";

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

const ui: Ui = {
  pick: (items, placeHolder) => Promise.resolve(vscode.window.showQuickPick(items, { placeHolder })),
  info: (m) => void vscode.window.showInformationMessage(m),
  error: (m) => void vscode.window.showErrorMessage(m),
};

function workspaceDir(): string | undefined {
  const active = vscode.window.activeTextEditor?.document.uri;
  const folder =
    (active && vscode.workspace.getWorkspaceFolder(active)) ?? vscode.workspace.workspaceFolders?.[0];
  return folder?.uri.scheme === "file" ? folder.uri.fsPath : undefined;
}

/** MCP servers, each with one checkbox row per configured app. */
class McpTree implements vscode.TreeDataProvider<McpNode> {
  private readonly changed = new vscode.EventEmitter<void>();
  readonly onDidChangeTreeData = this.changed.event;
  /** Shows a message above the tree (servers cannot be read). */
  onMessage: (message: string | undefined) => void = () => {};

  refresh(): void {
    this.changed.fire();
  }

  async getChildren(node?: McpNode): Promise<McpNode[]> {
    if (node) return mcpChildren(node.server, settings().apps);
    try {
      const servers: McpServerEntry[] = await backend().listMcp();
      this.onMessage(undefined);
      return servers.map((server) => ({ server }));
    } catch (e) {
      this.onMessage(`CC Switch is not reachable (${String((e as Error).message ?? e)})`);
      return [];
    }
  }

  getTreeItem(node: McpNode): vscode.TreeItem {
    if (!node.app) {
      const item = new vscode.TreeItem(
        node.server.name,
        vscode.TreeItemCollapsibleState.Collapsed,
      );
      item.description = mcpServerDescription(node.server);
      item.tooltip = node.server.description ?? node.server.id;
      item.contextValue = "mcpServer";
      return item;
    }
    const item = new vscode.TreeItem(appLabel(node.app), vscode.TreeItemCollapsibleState.None);
    item.checkboxState = node.enabled
      ? vscode.TreeItemCheckboxState.Checked
      : vscode.TreeItemCheckboxState.Unchecked;
    item.contextValue = node.enabled ? "mcpAppOn" : "mcpAppOff";
    return item;
  }
}

export function activate(context: vscode.ExtensionContext): void {
  const item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  item.command = "ccSwitch.switchProvider";
  item.text = "$(arrow-swap) CC Switch";
  item.show();
  context.subscriptions.push(item);

  const tree = new McpTree();
  const view = vscode.window.createTreeView("ccSwitch.mcp", {
    treeDataProvider: tree,
    manageCheckboxStateManually: true,
  });
  tree.onMessage = (message) => (view.message = message);
  context.subscriptions.push(view);

  const status = new StatusController(
    backend,
    () => settings().apps,
    {
      set: (text, tooltip) => {
        item.text = text;
        item.tooltip = tooltip;
      },
    },
    () => tree.refresh(),
  );
  context.subscriptions.push({ dispose: () => status.dispose() });

  // Live updates through the local API; polling covers the CLI fallback
  // and reconnects when the app restarts.
  let resubscribe: NodeJS.Timeout | undefined;
  const connect = async () => {
    if (await status.subscribe(() => scheduleResubscribe())) void status.refresh();
  };
  const scheduleResubscribe = () => {
    if (resubscribe) return;
    resubscribe = setTimeout(() => {
      resubscribe = undefined;
      void connect();
    }, 10_000);
  };
  context.subscriptions.push({ dispose: () => resubscribe && clearTimeout(resubscribe) });

  const refresh = async () => {
    await status.refresh();
    tree.refresh();
  };

  context.subscriptions.push(
    vscode.commands.registerCommand("ccSwitch.switchProvider", async () => {
      if (await switchProvider(backend(), ui, settings().apps)) await status.refresh();
    }),
    vscode.commands.registerCommand("ccSwitch.refresh", refresh),
    vscode.commands.registerCommand("ccSwitch.pinProvider", () =>
      pinProvider(backend(), ui, workspaceDir()),
    ),
    vscode.commands.registerCommand("ccSwitch.unpinProvider", () =>
      unpinProvider(backend(), ui, workspaceDir()),
    ),
    vscode.commands.registerCommand("ccSwitch.mcp.refresh", () => tree.refresh()),
    vscode.commands.registerCommand("ccSwitch.mcp.enable", async (node?: McpNode) => {
      if (node?.app && (await toggleMcp(backend(), ui, node.server.id, node.app, true))) {
        tree.refresh();
      }
    }),
    vscode.commands.registerCommand("ccSwitch.mcp.disable", async (node?: McpNode) => {
      if (node?.app && (await toggleMcp(backend(), ui, node.server.id, node.app, false))) {
        tree.refresh();
      }
    }),
    view.onDidChangeCheckboxState(async (e) => {
      for (const [node, state] of e.items) {
        if (!node.app) continue;
        await toggleMcp(
          backend(),
          ui,
          node.server.id,
          node.app,
          state === vscode.TreeItemCheckboxState.Checked,
        );
      }
      tree.refresh();
    }),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("ccSwitch")) {
        void connect();
        void refresh();
      }
    }),
  );

  const timer = setInterval(() => {
    if (!status.live) {
      void status.refresh();
      scheduleResubscribe();
    }
  }, settings().refreshIntervalSeconds * 1000);
  context.subscriptions.push({ dispose: () => clearInterval(timer) });
  void status.refresh();
  void connect();
}

export function deactivate(): void {}
