export declare const KEY_FILE: string;
export declare const FINGERPRINT_DOCS: string[];
export declare function formatFingerprint(fpr: string): string;
export declare function fingerprintBlock(fpr: string | null): string;
export declare function replaceBlock(text: string, fpr: string | null): string;
export declare function readBlock(text: string): string | null;
export declare function pinFingerprint(root: string, fpr: string): string[];
