import { useState } from "react";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { SwitchPreviewDialog } from "./SwitchPreviewDialog";

/**
 * LIVE-F1: when "Preview changes before switching" is on, a switch first
 * shows the dry-run diff and only switches after confirmation.
 */
export function useSwitchWithPreview(
  appId: AppId,
  enabled: boolean,
  switchProvider: (provider: Provider) => unknown,
) {
  const [target, setTarget] = useState<Provider | null>(null);

  const handleSwitch = (provider: Provider) => {
    // Claude Desktop writes through its own profile flow; no preview there
    if (enabled && appId !== "claude-desktop") {
      setTarget(provider);
    } else {
      void switchProvider(provider);
    }
  };

  const dialog = (
    <SwitchPreviewDialog
      appId={appId}
      provider={target}
      onCancel={() => setTarget(null)}
      onConfirm={() => {
        const provider = target;
        setTarget(null);
        if (provider) void switchProvider(provider);
      }}
    />
  );

  return { handleSwitch, dialog };
}
