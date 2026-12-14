import type { TFunction } from "i18next";
import { toast } from "sonner";
import {
  describeEditorError,
  type BuildSettingsResult,
} from "../helpers/buildAppSettings";

/** Toast for an editor whose content cannot be parsed (the save is blocked). */
export function reportEditorError(
  t: TFunction,
  file: string,
  result: Extract<BuildSettingsResult, { ok: false }>,
) {
  toast.error(
    t("providerForm.saveBlockedInvalidEditor", {
      file,
      error: describeEditorError(t, result.error),
      defaultValue: "Cannot save: {{file}} is invalid. {{error}}",
    }),
  );
}
