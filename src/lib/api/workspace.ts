import { invoke } from "./invoke";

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

/** Metadata-only status of a workspace file (no content is read). */
export interface WorkspaceFileStatus {
  filename: string;
  exists: boolean;
  sizeBytes: number | null;
  /** Seconds since the Unix epoch. */
  modifiedAt: number | null;
  /** Why the file can't be read; null for readable and for missing files. */
  error: string | null;
}

/** Workspace directories as resolved from openclaw.json. */
export interface OpenClawWorkspaceDirs {
  workspace: string;
  memory: string;
}

export const workspaceApi = {
  async getDirectories(): Promise<OpenClawWorkspaceDirs> {
    return invoke<OpenClawWorkspaceDirs>("get_openclaw_workspace_dir");
  },

  async readFile(filename: string): Promise<string | null> {
    return invoke<string | null>("read_workspace_file", { filename });
  },

  async writeFile(filename: string, content: string): Promise<void> {
    return invoke<void>("write_workspace_file", { filename, content });
  },

  async getFileStatus(filenames: string[]): Promise<WorkspaceFileStatus[]> {
    return invoke<WorkspaceFileStatus[]>("workspace_file_status", {
      filenames,
    });
  },

  async listDailyMemoryFiles(): Promise<DailyMemoryFileInfo[]> {
    return invoke<DailyMemoryFileInfo[]>("list_daily_memory_files");
  },

  async readDailyMemoryFile(filename: string): Promise<string | null> {
    return invoke<string | null>("read_daily_memory_file", { filename });
  },

  async writeDailyMemoryFile(filename: string, content: string): Promise<void> {
    return invoke<void>("write_daily_memory_file", { filename, content });
  },

  async deleteDailyMemoryFile(filename: string): Promise<void> {
    return invoke<void>("delete_daily_memory_file", { filename });
  },

  async searchDailyMemoryFiles(
    query: string,
  ): Promise<DailyMemorySearchResult[]> {
    return invoke<DailyMemorySearchResult[]>("search_daily_memory_files", {
      query,
    });
  },

  async openDirectory(subdir: "workspace" | "memory"): Promise<void> {
    await invoke("open_workspace_directory", { subdir });
  },
};
