import type { Story } from "@ladle/react";
import { Bell, Moon, Power } from "lucide-react";
import { useState } from "react";
import { ToggleRow } from "@/components/ui/toggle-row";

export default { title: "Settings rows" };

export const ToggleRows: Story = () => {
  const [launch, setLaunch] = useState(true);
  const [tray, setTray] = useState(false);
  return (
    <div className="max-w-xl space-y-3">
      <ToggleRow
        icon={<Power className="h-4 w-4" />}
        title="Launch at login"
        description="Start CC Switch when you sign in."
        checked={launch}
        onCheckedChange={setLaunch}
      />
      <ToggleRow
        icon={<Moon className="h-4 w-4" />}
        title="Minimize to tray"
        checked={tray}
        onCheckedChange={setTray}
      />
      <ToggleRow
        icon={<Bell className="h-4 w-4" />}
        title="Notifications (disabled)"
        description="Disabled rows keep their state."
        checked
        onCheckedChange={() => undefined}
        disabled
      />
    </div>
  );
};
