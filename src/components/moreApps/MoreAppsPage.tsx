import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import {
  declarativeAppsApi,
  declarativeAppsKey,
} from "@/lib/api/declarativeApps";
import { DeclarativeAppCard } from "./DeclarativeAppCard";

/** PL-06: CLIs supported through declarative specs (built-in + plugins). */
export function MoreAppsPage() {
  const { t } = useTranslation();
  const { data: apps, isLoading } = useQuery({
    queryKey: declarativeAppsKey,
    queryFn: () => declarativeAppsApi.list(),
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-6 pb-16">
      <p className="mb-4 text-sm text-muted-foreground">
        {t("moreApps.description")}
      </p>
      {isLoading && (
        <p className="text-sm text-muted-foreground">{t("common.loading")}</p>
      )}
      <div className="space-y-4">
        {apps?.map((app) => (
          <DeclarativeAppCard key={app.spec.id} app={app} />
        ))}
      </div>
    </div>
  );
}
