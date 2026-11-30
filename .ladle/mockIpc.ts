// DX-03: Tauri IPC mock for Ladle. Every command resolves to `null` unless a
// story answers it with `setMockCommand`.
import { mockIPC } from "@tauri-apps/api/mocks";

const answers = new Map<string, unknown>();

/** Answer `command` with `value` in the mocked IPC (stories only). */
export function setMockCommand(command: string, value: unknown) {
  answers.set(command, value);
}

mockIPC((cmd) => (answers.has(cmd) ? answers.get(cmd) : null), {
  shouldMockEvents: true,
});
