/**
 * Sync versions used by this build. They mirror `PROTOCOL_VERSION`,
 * `DB_COMPAT_VERSION` and `REMOTE_LAYOUT_VERSION` in
 * `src-tauri/src/services/sync_protocol.rs`; tests/contract/syncProtocol.test.ts
 * fails when they drift apart.
 */
export const SYNC_PROTOCOL_VERSION = 3;
export const SYNC_DB_COMPAT_VERSION = 6;
export const SYNC_REMOTE_LAYOUT_VERSION = 2;

/** Version segments of the remote snapshot directory, e.g. `v2/db-v6`. */
export const SYNC_REMOTE_VERSION_PATH = `v${SYNC_REMOTE_LAYOUT_VERSION}/db-v${SYNC_DB_COMPAT_VERSION}`;
