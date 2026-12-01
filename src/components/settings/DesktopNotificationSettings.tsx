import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ArrowRightLeft,
  Bell,
  CircleDollarSign,
  Download,
  Gauge,
  RefreshCcw,
  ShieldAlert,
  Wallet,
} from "lucide-react";
import { ToggleRow } from "@/components/ui/toggle-row";
import {
  NOTIFICATION_EVENTS,
  isNotificationEnabled,
} from "@/lib/notifications/service";
import type { NotificationEvent, NotificationSettings } from "@/types";

const EVENT_ICONS: Record<NotificationEvent, React.ReactNode> = {
  failoverSwitch: <ArrowRightLeft className="h-4 w-4 text-blue-500" />,
  breakerOpen: <ShieldAlert className="h-4 w-4 text-red-500" />,
  quotaNearLimit: <Gauge className="h-4 w-4 text-orange-500" />,
  syncConflict: <RefreshCcw className="h-4 w-4 text-purple-500" />,
  updateAvailable: <Download className="h-4 w-4 text-green-500" />,
  switchFailed: <AlertTriangle className="h-4 w-4 text-yellow-500" />,
  budgetAlert: <CircleDollarSign className="h-4 w-4 text-amber-500" />,
  lowBalance: <Wallet className="h-4 w-4 text-amber-500" />,
};

interface DesktopNotificationSettingsProps {
  value: NotificationSettings | undefined;
  onChange: (value: NotificationSettings) => void;
}

/** One switch per desktop notification event (CCS-727). */
export function DesktopNotificationSettings({
  value,
  onChange,
}: DesktopNotificationSettingsProps) {
  const { t } = useTranslation();

  return (
    <section className="space-y-4" data-settings-anchor="notifications">
      <div className="flex items-center gap-2 pb-2 border-b border-border/40">
        <Bell className="h-4 w-4 text-primary" />
        <h3 className="text-sm font-medium">
          {t("settings.desktopNotifications.title")}
        </h3>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.desktopNotifications.description")}
      </p>
      <div className="space-y-3">
        {NOTIFICATION_EVENTS.map((event) => (
          <ToggleRow
            key={event}
            anchor={`notifications-${event}`}
            icon={EVENT_ICONS[event]}
            title={t(`settings.desktopNotifications.${event}`)}
            checked={isNotificationEnabled(value, event)}
            onCheckedChange={(checked) =>
              onChange({ ...(value ?? {}), [event]: checked })
            }
          />
        ))}
      </div>
    </section>
  );
}
