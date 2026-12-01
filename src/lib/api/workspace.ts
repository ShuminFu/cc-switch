import { commands } from "@/types/generated/commands";
import type { DailyMemoryFileInfo } from "@/types/generated/DailyMemoryFileInfo";
import type { DailyMemorySearchResult } from "@/types/generated/DailyMemorySearchResult";
export type { DailyMemoryFileInfo, DailyMemorySearchResult };

export const workspaceApi = {
  async readFile(filename: string): Promise<string | null> {
    return commands.readWorkspaceFile({ filename });
  },

  async writeFile(filename: string, content: string): Promise<void> {
    return commands.writeWorkspaceFile({ filename, content });
  },

  async listDailyMemoryFiles(): Promise<DailyMemoryFileInfo[]> {
    return commands.listDailyMemoryFiles();
  },

  async readDailyMemoryFile(filename: string): Promise<string | null> {
    return commands.readDailyMemoryFile({ filename });
  },

  async writeDailyMemoryFile(filename: string, content: string): Promise<void> {
    return commands.writeDailyMemoryFile({ filename, content });
  },

  async deleteDailyMemoryFile(filename: string): Promise<void> {
    return commands.deleteDailyMemoryFile({ filename });
  },

  async searchDailyMemoryFiles(
    query: string,
  ): Promise<DailyMemorySearchResult[]> {
    return commands.searchDailyMemoryFiles({
      query,
    });
  },

  async openDirectory(subdir: "workspace" | "memory"): Promise<void> {
    await commands.openWorkspaceDirectory({ subdir });
  },
};
