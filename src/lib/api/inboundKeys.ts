/**
 * Inbound API keys of the local routing server (CCS-711): who may call the
 * proxy, with per-key usage, budgets and model allowlists. Mirrors
 * src-tauri/src/commands/inbound_keys.rs.
 */
import { typedInvoke } from "./commands";
import type {
  CreatedInboundKey,
  InboundKeyInput,
  InboundKeyView,
} from "@/types/proxy";

export const inboundKeysApi = {
  async list(): Promise<InboundKeyView[]> {
    return typedInvoke("list_inbound_keys");
  },

  /** The returned secret is shown once and never stored in plain text. */
  async create(input: InboundKeyInput): Promise<CreatedInboundKey> {
    return typedInvoke("create_inbound_key", { input });
  },

  async update(
    id: string,
    input: InboundKeyInput & { enabled: boolean },
  ): Promise<InboundKeyView> {
    return typedInvoke("update_inbound_key", { id, input });
  },

  async remove(id: string): Promise<boolean> {
    return typedInvoke("delete_inbound_key", { id });
  },
};
