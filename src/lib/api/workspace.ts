import { commands as workspaceCommands } from "./bindings/workspace";
import { unwrap } from "@/lib/api/invoke";

export interface DailyMemoryFileInfo {
  filename: string;
  date: string;
  sizeBytes: number;
  modifiedAt: number;
  preview: string;
}

export interface DailyMemorySearchResult {
  filename: string;
  date: string;
  sizeBytes: number;
  modifiedAt: number;
  snippet: string;
  matchCount: number;
}

export const workspaceApi = {
  async readFile(filename: string): Promise<string | null> {
    return unwrap(workspaceCommands.readWorkspaceFile(filename));
  },

  async writeFile(filename: string, content: string): Promise<void> {
    return unwrap(workspaceCommands.writeWorkspaceFile(filename, content));
  },

  async listDailyMemoryFiles(): Promise<DailyMemoryFileInfo[]> {
    return unwrap(workspaceCommands.listDailyMemoryFiles());
  },

  async readDailyMemoryFile(filename: string): Promise<string | null> {
    return unwrap(workspaceCommands.readDailyMemoryFile(filename));
  },

  async writeDailyMemoryFile(filename: string, content: string): Promise<void> {
    return unwrap(workspaceCommands.writeDailyMemoryFile(filename, content));
  },

  async deleteDailyMemoryFile(filename: string): Promise<void> {
    return unwrap(workspaceCommands.deleteDailyMemoryFile(filename));
  },

  async searchDailyMemoryFiles(
    query: string,
  ): Promise<DailyMemorySearchResult[]> {
    return unwrap(workspaceCommands.searchDailyMemoryFiles(query));
  },

  async openDirectory(subdir: "workspace" | "memory"): Promise<void> {
    await unwrap(workspaceCommands.openWorkspaceDirectory(subdir));
  },
};
