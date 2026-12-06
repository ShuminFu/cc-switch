import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";

export const CODEX_OFFICIAL_PROVIDER_ID = "codex-official";

/** Keep the UI capability rule aligned with the Rust takeover policy. */
export function supportsOfficialProxyTakeover(
  appId: AppId,
  provider: Pick<Provider, "id" | "category">,
): boolean {
  return (
    appId === "codex" &&
    provider.id === CODEX_OFFICIAL_PROVIDER_ID &&
    provider.category === "official"
  );
}

/**
 * Apps whose providers are stored additively and keyed by a user-editable
 * provider key (OpenCode / OpenClaw / Hermes). Mirrors the Rust
 * `AppType::is_additive_mode`: for these apps the submitted `providerKey`
 * becomes the provider id (on add) or renames it (on edit).
 */
export function isAdditiveProviderApp(appId: AppId): boolean {
  return appId === "opencode" || appId === "openclaw" || appId === "hermes";
}
