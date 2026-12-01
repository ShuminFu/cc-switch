export declare const CATALOG_FORMAT: string;
export declare function validateCatalog(doc: unknown): string[];
export declare function checkCatalog(options: {
  data: Buffer | string;
  signature: string;
  pubkey: string;
  bundledVersion?: number;
}): {
  ok: boolean;
  problems: string[];
  catalog: Record<string, unknown> | null;
  presetCount: number;
};
export declare function tamperCache(dir: string): {
  file: string;
  backup: string;
};
export declare function restoreCache(dir: string): { file: string };
