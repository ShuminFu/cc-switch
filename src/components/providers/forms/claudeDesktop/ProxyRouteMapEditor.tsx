import { useTranslation } from "react-i18next";
import { Download, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { ClaudeApiFormat } from "@/types";
import type { FetchedModel } from "@/lib/api/model-fetch";
import { ModelDropdown } from "../shared/ModelDropdown";
import {
  routeRoleFromId,
  type RouteRow,
  type RouteRowValues,
} from "./routeRows";

export interface RouteEditorProps {
  routes: RouteRow[];
  updateRoute: (index: number, patch: Partial<RouteRowValues>) => void;
  fetchedModels: FetchedModel[];
  usesManagedOAuth: boolean;
  isFetchingModels: boolean;
  handleFetchModels: () => void;
}

interface ProxyRouteMapEditorProps extends RouteEditorProps {
  apiFormat: ClaudeApiFormat;
  setApiFormat: (value: ClaudeApiFormat) => void;
}

/** Proxy mode: API format plus the fixed Sonnet/Opus/Fable/Haiku route map. */
export function ProxyRouteMapEditor({
  apiFormat,
  setApiFormat,
  routes,
  updateRoute,
  fetchedModels,
  usesManagedOAuth,
  isFetchingModels,
  handleFetchModels,
}: ProxyRouteMapEditorProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-4 rounded-lg border border-border-default p-4">
      <div className="space-y-2">
        <Label>{t("providerForm.apiFormat")}</Label>
        <Select
          value={apiFormat}
          onValueChange={(value) => setApiFormat(value as ClaudeApiFormat)}
        >
          <SelectTrigger className="w-full">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="anthropic">
              {t("providerForm.apiFormatAnthropic")}
            </SelectItem>
            <SelectItem value="openai_chat">
              {t("providerForm.apiFormatOpenAIChat")}
            </SelectItem>
            <SelectItem value="openai_responses">
              {t("providerForm.apiFormatOpenAIResponses")}
            </SelectItem>
            <SelectItem value="gemini_native">
              {t("providerForm.apiFormatGeminiNative")}
            </SelectItem>
          </SelectContent>
        </Select>
      </div>

      <div className="space-y-3">
        <div className="space-y-1 border-t border-border-default pt-4">
          <div className="flex items-center justify-between">
            <Label>{t("claudeDesktop.routeMapTitle")}</Label>
            {!usesManagedOAuth && (
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={handleFetchModels}
                disabled={isFetchingModels}
                className="h-7 gap-1"
              >
                {isFetchingModels ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                {t("providerForm.fetchModels")}
              </Button>
            )}
          </div>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {t("claudeDesktop.routeMapHint")}
          </p>
        </div>

        <div className="hidden grid-cols-[140px_1fr_1fr_116px] gap-2 px-1 text-xs font-medium text-muted-foreground md:grid">
          <span>{t("claudeDesktop.routeModelLabel")}</span>
          <span>{t("claudeDesktop.labelOverrideLabel")}</span>
          <span>{t("claudeDesktop.upstreamModelLabel")}</span>
          <span>{t("claudeDesktop.supports1mLabel")}</span>
        </div>
        {routes.map((route, index) => {
          const role = routeRoleFromId(route.route);
          const roleLabel =
            role === "opus"
              ? t("claudeDesktop.routeRoleOpus", {
                  defaultValue: "Opus",
                })
              : role === "haiku"
                ? t("claudeDesktop.routeRoleHaiku", {
                    defaultValue: "Haiku",
                  })
                : role === "fable"
                  ? t("claudeDesktop.routeRoleFable", {
                      defaultValue: "Fable",
                    })
                  : t("claudeDesktop.routeRoleSonnet", {
                      defaultValue: "Sonnet",
                    });
          // Haiku 档示范映射到轻量模型（flash），其余档映射到 pro；
          // 两列占位联动，保持每行「菜单显示名 ↔ 实际请求模型」品牌一致。
          const isHaikuRole = role === "haiku";
          const labelPlaceholder = isHaikuRole
            ? "DeepSeek V4 Flash"
            : "DeepSeek V4 Pro";
          const modelPlaceholder = isHaikuRole
            ? "deepseek-v4-flash"
            : "deepseek-v4-pro";
          return (
            <div
              key={route.rowId}
              className="grid grid-cols-1 gap-2 md:grid-cols-[140px_1fr_1fr_116px]"
            >
              <div className="flex h-9 items-center rounded-md border border-input bg-muted px-3 text-sm font-medium text-muted-foreground">
                {roleLabel}
              </div>
              <Input
                value={route.labelOverride}
                onChange={(event) =>
                  updateRoute(index, {
                    labelOverride: event.target.value,
                  })
                }
                placeholder={labelPlaceholder}
              />
              <div className="flex gap-1">
                <Input
                  value={route.model}
                  onChange={(event) =>
                    updateRoute(index, { model: event.target.value })
                  }
                  placeholder={modelPlaceholder}
                  className="flex-1"
                />
                {fetchedModels.length > 0 && (
                  <ModelDropdown
                    models={fetchedModels}
                    onSelect={(id) =>
                      updateRoute(index, {
                        model: id,
                        labelOverride: route.labelOverride || id,
                      })
                    }
                  />
                )}
              </div>
              <label className="flex h-9 items-center gap-2 text-sm text-muted-foreground">
                <Checkbox
                  checked={route.supports1m}
                  onCheckedChange={(checked) =>
                    updateRoute(index, {
                      supports1m: checked === true,
                    })
                  }
                />
                {t("claudeDesktop.supports1mShort", {
                  defaultValue: "1M",
                })}
              </label>
            </div>
          );
        })}
      </div>
    </div>
  );
}
