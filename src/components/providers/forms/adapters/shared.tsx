import type { ReactNode } from "react";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import type { AppStateContext, AppSubmit } from "./types";

/** Apps whose providers are never detected as Copilot / Codex OAuth by preset or endpoint. */
export const NO_MANAGED_AUTH_SOURCE: AppSubmit["managedAuth"] = {
  presetProviderType: undefined,
  baseUrl: "",
};

/** JSON editor bound to the form's settingsConfig (OpenCode / OpenClaw / Hermes). */
export function settingsJsonEditor(
  ctx: AppStateContext,
  placeholder: string,
): ReactNode {
  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="settingsConfig">{ctx.t("provider.configJson")}</Label>
        <JsonEditor
          value={ctx.form.getValues("settingsConfig")}
          onChange={(config) => ctx.form.setValue("settingsConfig", config)}
          placeholder={placeholder}
          rows={14}
          showValidation={true}
          language="json"
          darkMode={ctx.isDarkMode}
        />
      </div>
      {ctx.settingsConfigErrorField}
    </>
  );
}
