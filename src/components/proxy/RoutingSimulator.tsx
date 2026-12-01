import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation } from "@tanstack/react-query";
import { FlaskConical, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { AppId } from "@/lib/api";
import {
  proxyToolsApi,
  type RoutingSimulationInput,
  type RoutingSimulationResult,
} from "@/lib/api/proxyTools";
import { extractErrorMessage } from "@/utils/errorUtils";

const selectClass =
  "h-8 w-full rounded-md border border-input bg-background px-2 text-sm";

/** Form state of the simulator (all strings, as typed). */
interface SimulatorForm {
  model: string;
  sizeKb: string;
  stream: boolean;
  hasTools: boolean;
  project: string;
  cwd: string;
  sessionId: string;
  time: string;
  tokens: string;
}

const emptyForm: SimulatorForm = {
  model: "",
  sizeKb: "",
  stream: true,
  hasTools: true,
  project: "",
  cwd: "",
  sessionId: "",
  time: "",
  tokens: "",
};

const orNull = (value: string) => (value.trim() === "" ? null : value.trim());

/** Turn the form into the command's input (exported for tests). */
export function toSimulationInput(form: SimulatorForm): RoutingSimulationInput {
  const kb = Number(form.sizeKb);
  const tokens = Number(form.tokens);
  return {
    model: form.model.trim(),
    bodyBytes:
      form.sizeKb.trim() !== "" && Number.isFinite(kb) && kb >= 0
        ? Math.round(kb * 1024)
        : 0,
    stream: form.stream,
    hasTools: form.hasTools,
    projectId: orNull(form.project),
    cwd: orNull(form.cwd),
    sessionId: orNull(form.sessionId),
    time: orNull(form.time),
    estimatedTokens:
      form.tokens.trim() !== "" && Number.isFinite(tokens) && tokens >= 0
        ? Math.round(tokens)
        : null,
    body: null,
  };
}

/** RT-06: "which provider would serve this?" without sending anything. */
export function RoutingSimulator({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const [form, setForm] = useState<SimulatorForm>(emptyForm);
  const simulate = useMutation({
    mutationFn: (input: RoutingSimulationInput) =>
      proxyToolsApi.simulateRouting(appType, input),
  });
  const result: RoutingSimulationResult | undefined = simulate.data;
  const set = (patch: Partial<SimulatorForm>) =>
    setForm((current) => ({ ...current, ...patch }));
  const text = (
    key: keyof SimulatorForm,
    label: string,
    placeholder?: string,
    type?: string,
  ) => (
    <label className="space-y-1 text-xs">
      <span>{label}</span>
      <Input
        className="h-8"
        type={type}
        value={String(form[key])}
        placeholder={placeholder}
        onChange={(e) => set({ [key]: e.target.value })}
      />
    </label>
  );

  return (
    <section
      className="space-y-3 rounded-lg border border-border/50 p-4"
      data-setting-id="routingSimulator"
    >
      <div>
        <h4 className="text-sm font-semibold">
          {t("proxyTools.simulator.title")}
        </h4>
        <p className="text-xs text-muted-foreground">
          {t("proxyTools.simulator.description")}
        </p>
      </div>
      <div className="grid grid-cols-1 gap-2 md:grid-cols-3">
        {text("model", t("proxyTools.simulator.model"), "claude-sonnet-4-5")}
        {text("sizeKb", t("proxyTools.simulator.sizeKb"), "64", "number")}
        {text("tokens", t("proxyTools.simulator.tokens"), "120000", "number")}
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.stream")}</span>
          <select
            className={selectClass}
            value={form.stream ? "yes" : "no"}
            onChange={(e) => set({ stream: e.target.value === "yes" })}
          >
            <option value="yes">{t("proxyTools.routing.yes")}</option>
            <option value="no">{t("proxyTools.routing.no")}</option>
          </select>
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.hasTools")}</span>
          <select
            className={selectClass}
            value={form.hasTools ? "yes" : "no"}
            onChange={(e) => set({ hasTools: e.target.value === "yes" })}
          >
            <option value="yes">{t("proxyTools.routing.yes")}</option>
            <option value="no">{t("proxyTools.routing.no")}</option>
          </select>
        </label>
        {text("time", t("proxyTools.simulator.time"), undefined, "time")}
        {text("project", t("proxyTools.simulator.project"))}
        {text("cwd", t("proxyTools.simulator.cwd"), "/work/client-a/api")}
        {text("sessionId", t("proxyTools.routing.sessionId"))}
      </div>
      <Button
        size="sm"
        variant="outline"
        disabled={simulate.isPending}
        onClick={() => simulate.mutate(toSimulationInput(form))}
      >
        {simulate.isPending ? (
          <Loader2 className="mr-1 h-4 w-4 animate-spin" />
        ) : (
          <FlaskConical className="mr-1 h-4 w-4" />
        )}
        {t("proxyTools.simulator.run")}
      </Button>
      {simulate.isError && (
        <p className="text-xs text-red-600">
          {extractErrorMessage(simulate.error)}
        </p>
      )}
      {result && (
        <div className="space-y-2 text-sm" data-testid="routing-simulation">
          {result.matchedRuleName && (
            <p className="text-xs text-muted-foreground">
              {t("proxyTools.simulator.matchedRule", {
                name: result.matchedRuleName,
              })}
            </p>
          )}
          {result.estimatedTokens != null && (
            <p className="text-xs text-muted-foreground">
              {t("proxyTools.simulator.estimated", {
                tokens: result.estimatedTokens,
              })}
            </p>
          )}
          {result.error && (
            <p className="text-xs text-red-600">{result.error}</p>
          )}
          <div>
            <h5 className="text-xs font-semibold">
              {t("proxyTools.simulator.order")}
            </h5>
            {result.candidates.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                {t("proxyTools.simulator.none")}
              </p>
            ) : (
              <ol className="list-decimal pl-5">
                {result.candidates.map((c) => (
                  <li key={c.providerId}>{c.providerName}</li>
                ))}
              </ol>
            )}
          </div>
          {result.decisions.length > 0 && (
            <div>
              <h5 className="text-xs font-semibold">
                {t("proxyTools.simulator.reasons")}
              </h5>
              <ul className="space-y-1 text-xs">
                {result.decisions.map((d) => (
                  <li key={`${d.providerId}-${d.reason}`}>
                    <span className="font-medium">{d.providerName}</span>
                    {": "}
                    {t(`proxyTools.simulator.reason.${d.reason}`, {
                      defaultValue: d.reason,
                    })}
                    {d.detail ? ` (${d.detail})` : ""}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
