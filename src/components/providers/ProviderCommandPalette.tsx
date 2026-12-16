import { lazy, Suspense, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import { useShortcut } from "@/lib/shortcuts";

export interface PaletteNavigation {
  activeApp: AppId;
  setActiveApp: (app: AppId) => void;
  /** Open a page by view id (settings, sessions, mcp, ...). */
  openPage: (view: PalettePage) => void;
}

export type PalettePage =
  | "providers"
  | "settings"
  | "sessions"
  | "mcp"
  | "prompts"
  | "skills";

// cmdk and the palette body are a separate chunk, loaded on the first
// Cmd/Ctrl+K (CCS-094).
const LazyProviderCommandPaletteDialog = lazy(() =>
  import("./ProviderCommandPaletteDialog").then((module) => ({
    default: module.ProviderCommandPaletteDialog,
  })),
);

/**
 * Cmd/Ctrl+K quick switcher (FE-ARCH-16, FE-PROV-35). Registers the shortcut
 * and mounts the palette body once it is first opened.
 */
export function ProviderCommandPalette({
  navigation,
}: {
  navigation: PaletteNavigation;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [loaded, setLoaded] = useState(false);

  useShortcut(
    {
      id: "palette.open",
      keys: "mod+k",
      label: t("palette.shortcut", {
        defaultValue: "Open the command palette",
      }),
      allowInInput: true,
    },
    () => {
      setLoaded(true);
      setOpen((value) => !value);
    },
  );

  if (!loaded) return null;
  return (
    <Suspense fallback={null}>
      <LazyProviderCommandPaletteDialog
        navigation={navigation}
        open={open}
        setOpen={setOpen}
      />
    </Suspense>
  );
}
