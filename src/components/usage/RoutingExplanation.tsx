import { useTranslation } from "react-i18next";

/**
 * The routing explanation stored with a request (CCS-1306), shown in the
 * request-log detail. Loaded with the routing feature copy only when a
 * request has one.
 */
export default function RoutingExplanation({ text }: { text: string }) {
  const { t } = useTranslation();
  return (
    <div className="rounded-lg border p-4" data-testid="routing-explanation">
      <h3 className="mb-1 font-semibold">{t("routing.explanation.title")}</h3>
      <p className="mb-2 text-xs text-muted-foreground">
        {t("routing.explanation.hint")}
      </p>
      <p className="break-words font-mono text-xs">{text}</p>
    </div>
  );
}
