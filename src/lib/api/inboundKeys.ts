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

  /**
   * New secret for a key (CCS-1308); the previous one keeps working for
   * `graceMinutes`. The returned secret is shown once.
   */
  async rotate(id: string, graceMinutes: number): Promise<CreatedInboundKey> {
    return typedInvoke("rotate_inbound_key", { id, graceMinutes });
  },

  /**
   * Replaces the Claude Desktop gateway token (CCS-910); resolves to whether
   * the Claude Desktop profile was rewritten with it.
   */
  async rotateGatewayToken(): Promise<boolean> {
    return typedInvoke("rotate_claude_desktop_gateway_token");
  },
};
