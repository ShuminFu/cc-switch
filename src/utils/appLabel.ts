/**
 * Display name of an app id (`claude`, `grokbuild`, ...) from the `apps.*`
 * locale keys. Unknown ids fall back to the raw id.
 */
export function getAppLabel(appId: string, t: (key: string) => string): string {
  const key = `apps.${appId}`;
  const label = t(key);
  return label === key ? appId : label;
}
