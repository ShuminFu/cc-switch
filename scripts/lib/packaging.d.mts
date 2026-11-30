export type Channel = "homebrew" | "winget" | "scoop" | "aur" | "flatpak";

export declare const CHANNELS: Channel[];
export declare const CHANNEL_ASSETS: Record<Channel, string[]>;

export declare function assetNames(tag: string): Record<string, string>;
export declare function parseTag(tag: string): string;
export declare function parseChecksums(text: string): Record<string, string>;
export declare function hashDirectory(dir: string): Record<string, string>;
export declare function flatpakManifest(
  manifest: string,
  vars: Record<string, string>,
): string;
export declare function metainfoWithRelease(
  xml: string,
  version: string,
  date: string,
): string;

export interface RenderOptions {
  tag: string;
  repo: string;
  date: string;
  checksums: Record<string, string>;
  templatesDir: string;
  flatpakDir: string;
  channels?: string[];
}

export declare function renderPackages(options: RenderOptions): {
  files: Record<string, string>;
  missing: Record<string, string[]>;
};
