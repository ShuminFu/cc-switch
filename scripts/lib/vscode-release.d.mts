export declare function pngSize(
  buf: Buffer,
): { width: number; height: number } | null;
export declare function minVersion(range: string | undefined): number[] | null;
export interface ExtensionManifest {
  name: string;
  version: string;
  publisher: string;
  [key: string]: unknown;
}
export declare function checkExtension(dir: string): {
  problems: string[];
  pkg: ExtensionManifest;
};
export declare function extensionId(pkg: ExtensionManifest): string;
export declare function vsixName(pkg: ExtensionManifest): string;
export interface PublishStep {
  id: "marketplace" | "open-vsx";
  token: string;
  cmd: string;
  action: "publish" | "skip";
  reason: string;
}
export declare function publishPlan(
  pkg: ExtensionManifest,
  options?: {
    tokens?: Record<string, boolean>;
    published?: Record<string, string[]>;
  },
): PublishStep[];
