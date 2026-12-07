import fs from "node:fs";
import path from "node:path";

/** Repository root (this file lives in `tests/config/`). */
export const REPO_ROOT = path.resolve(__dirname, "..", "..");

/** Frontend source directory scanned by the static config tests. */
export const SRC_DIR = path.join(REPO_ROOT, "src");

const SOURCE_EXTENSIONS = new Set([".ts", ".tsx"]);
const TEST_FILE_PATTERN = /\.test\.[cm]?[jt]sx?$/;

/**
 * Recursively lists the non-test `.ts` / `.tsx` files under `dir`
 * (absolute paths, sorted for stable assertions).
 */
export function listSourceFiles(dir: string = SRC_DIR): string[] {
  const files: string[] = [];
  const walk = (current: string) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const fullPath = path.join(current, entry.name);
      if (entry.isDirectory()) {
        walk(fullPath);
      } else if (
        entry.isFile() &&
        SOURCE_EXTENSIONS.has(path.extname(entry.name)) &&
        !TEST_FILE_PATTERN.test(entry.name)
      ) {
        files.push(fullPath);
      }
    }
  };
  walk(dir);
  return files.sort();
}

/** Path relative to `src/`, always with forward slashes. */
export function relativeToSrc(file: string): string {
  return path.relative(SRC_DIR, file).split(path.sep).join("/");
}

/** Reads and parses a JSON file relative to the repository root. */
export function readRepoJson<T>(...segments: string[]): T {
  return JSON.parse(
    fs.readFileSync(path.join(REPO_ROOT, ...segments), "utf8"),
  ) as T;
}

/**
 * Every `http(s)://` literal in the built-in provider preset modules
 * (`src/config/*ProviderPresets.ts`), de-duplicated and sorted.
 */
export function listPresetUrls(): string[] {
  const configDir = path.join(SRC_DIR, "config");
  const urls = new Set<string>();
  for (const name of fs.readdirSync(configDir)) {
    if (!/ProviderPresets\.ts$/.test(name)) continue;
    const content = fs.readFileSync(path.join(configDir, name), "utf8");
    for (const match of content.matchAll(/https?:\/\/[^\s"'`)<>\\\]]+/g)) {
      urls.add(match[0]);
    }
  }
  return [...urls].sort();
}
