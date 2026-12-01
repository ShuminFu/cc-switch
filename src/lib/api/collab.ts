import { commands } from "@/types/generated/commands";
import type { BundlePreview } from "@/types/generated/BundlePreview";
import type { FolderSyncSettings } from "@/types/generated/FolderSyncSettings";
import type { PolicyLocks } from "@/types/generated/PolicyLocks";
import type { PolicyViolation } from "@/types/generated/PolicyViolation";
import type { TeamPolicy } from "@/types/generated/TeamPolicy";
import type { TeamPolicyStatus } from "@/types/generated/TeamPolicyStatus";
import type { TeamSigningKey } from "@/types/generated/TeamSigningKey";
import type { TeamSubscription } from "@/types/generated/TeamSubscription";

export type {
  BundlePreview,
  FolderSyncSettings,
  PolicyLocks,
  PolicyViolation,
  TeamPolicy,
  TeamPolicyStatus,
  TeamSigningKey,
  TeamSubscription,
};

export const POLICY_STATUS_KEY = ["teamPolicyStatus"] as const;

/** CL-04: `ccswitch://v1/team?url=…&pubkey=…&name=…` */
export function buildTeamJoinLink(
  url: string,
  publicKey: string,
  name: string,
): string {
  const params = new URLSearchParams({ url, pubkey: publicKey });
  if (name.trim()) params.set("name", name.trim());
  return `ccswitch://v1/team?${params.toString()}`;
}

/** IPC for the phase-3 collaboration tickets (CL-02 … CL-06). */
export const collabApi = {
  // CL-06
  getFolderSync: () => commands.getFolderSyncSettings(),
  setFolderSync: (enabled: boolean, path: string, autoSync: boolean) =>
    commands.setFolderSyncSettings({ enabled, path, autoSync }),
  // CL-02
  policyStatus: () => commands.getTeamPolicyStatus(),
  // CL-03
  checkUpdates: () => commands.checkTeamBundleUpdates(),
  // CL-04
  previewJoin: (url: string, publicKey: string) =>
    commands.previewTeamJoin({ url, publicKey }),
  // CL-05
  signingKey: () => commands.getTeamSigningKey(),
  generateSigningKey: (passphrase: string, replace: boolean) =>
    commands.generateTeamSigningKey({ passphrase, replace }),
  deleteSigningKey: () => commands.deleteTeamSigningKey(),
  exportSigned: (
    team: string,
    bundleVersion: number,
    path: string,
    passphrase: string,
  ) =>
    commands.exportSignedTeamBundle({ team, bundleVersion, path, passphrase }),
  signFile: (path: string, passphrase: string) =>
    commands.signTeamBundleFile({ path, passphrase }),
};
