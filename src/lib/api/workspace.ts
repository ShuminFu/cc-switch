import { commands } from "@/types/generated/commands";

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
    return commands.readWorkspaceFile({ filename });
  },

  async writeFile(filename: string, content: string): Promise<void> {
    return commands.writeWorkspaceFile({ filename, content });
  },

  async listDailyMemoryFiles(): Promise<DailyMemoryFileInfo[]> {
    return commands.listDailyMemoryFiles<DailyMemoryFileInfo[]>();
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
    return commands.searchDailyMemoryFiles<DailyMemorySearchResult[]>({
      query,
    });
  },

  async openDirectory(subdir: "workspace" | "memory"): Promise<void> {
    await commands.openWorkspaceDirectory({ subdir });
  },
};
