/**
 * Sync manifest versions written by this build. They mirror `PROTOCOL_VERSION`
 * and `DB_COMPAT_VERSION` in `src-tauri/src/services/sync_protocol.rs`;
 * tests/contract/syncProtocol.test.ts fails when the two drift apart.
 */
export const SYNC_PROTOCOL_VERSION = 3;
export const SYNC_DB_COMPAT_VERSION = 6;
