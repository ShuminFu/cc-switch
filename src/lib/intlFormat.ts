/**
 * Number and date formatting follows the app language, not the OS locale
 * (CCS-1039). `pnpm check:i18n` rejects `toLocaleString()` and friends
 * without a locale; pass `appLocale()` (outside React) or use
 * `useFormatters()` (in components, which also re-render on a language
 * change).
 */
import i18n from "i18next";
import { intlLocale } from "@/i18n/languages";

/** Intl locale of the current app language, e.g. `de` or `zh-CN`. */
export const appLocale = (): string => intlLocale(i18n.language);
