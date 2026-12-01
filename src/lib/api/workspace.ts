import { typedInvoke } from "./commands";
import type {
  DailyMemoryFileInfo,
  DailyMemorySearchResult,
} from "@/types/generated/ipc";
export type {
  DailyMemoryFileInfo,
  DailyMemorySearchResult,
} from "@/types/generated/ipc";

export const workspaceApi = {
  async readFile(filename: string): Promise<string | null> {
    return typedInvoke("read_workspace_file", { filename });
  },

  async writeFile(filename: string, content: string): Promise<void> {
    return typedInvoke("write_workspace_file", { filename, content });
  },

  async listDailyMemoryFiles(): Promise<DailyMemoryFileInfo[]> {
    return typedInvoke("list_daily_memory_files");
  },

  async readDailyMemoryFile(filename: string): Promise<string | null> {
    return typedInvoke("read_daily_memory_file", { filename });
  },

  async writeDailyMemoryFile(filename: string, content: string): Promise<void> {
    return typedInvoke("write_daily_memory_file", { filename, content });
  },

  async deleteDailyMemoryFile(filename: string): Promise<void> {
    return typedInvoke("delete_daily_memory_file", { filename });
  },

  async searchDailyMemoryFiles(
    query: string,
  ): Promise<DailyMemorySearchResult[]> {
    return typedInvoke("search_daily_memory_files", {
      query,
    });
  },

  async openDirectory(subdir: "workspace" | "memory"): Promise<void> {
    await typedInvoke("open_workspace_directory", { subdir });
  },
};
