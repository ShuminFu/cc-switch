// MO-01/03/05/06: client keys, the web dashboard and phone pairing.
import { commands } from "@/types/generated/commands";
import type { ClientKeyRecord } from "@/types/generated/ClientKeyRecord";
import type { CreatedClientKey } from "@/types/generated/CreatedClientKey";
import type { PairingInfo } from "@/types/generated/PairingInfo";
import type { ProxyInstanceInfo } from "@/types/generated/ProxyInstanceInfo";

export type {
  ClientKeyRecord,
  CreatedClientKey,
  PairingInfo,
  ProxyInstanceInfo,
};

export type ClientKeyScope = "proxy" | "read" | "control";

export const CLIENT_KEY_SCOPES: ClientKeyScope[] = ["proxy", "read", "control"];

export const remoteAccessApi = {
  listClientKeys(): Promise<ClientKeyRecord[]> {
    return commands.listClientKeys();
  },
  createClientKey(
    name: string,
    scopes: ClientKeyScope[],
  ): Promise<CreatedClientKey> {
    return commands.createClientKey({ name, scopes });
  },
  revokeClientKey(id: string): Promise<void> {
    return commands.revokeClientKey({ id });
  },
  getWebDashboardEnabled(): Promise<boolean> {
    return commands.getWebDashboardEnabled();
  },
  setWebDashboardEnabled(enabled: boolean): Promise<void> {
    return commands.setWebDashboardEnabled({ enabled });
  },
  createPairingQr(): Promise<PairingInfo> {
    return commands.createPairingQr();
  },
  getProxyRunningElsewhere(): Promise<ProxyInstanceInfo | null> {
    return commands.getProxyRunningElsewhere();
  },
};
