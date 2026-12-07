/** DOM id shared by every provider form (Claude/Codex/…, Claude Desktop, Grok Build). */
export const PROVIDER_FORM_ID = "provider-form";

/**
 * Submits the mounted provider form as if its submit button were pressed
 * (runs its validation). A no-op when no provider form is mounted, e.g. on the
 * Add panel's universal-provider tab or while the Edit panel is loading.
 */
export function requestProviderFormSubmit(): void {
  const form = document.getElementById(PROVIDER_FORM_ID);
  if (form instanceof HTMLFormElement) {
    form.requestSubmit();
  }
}
