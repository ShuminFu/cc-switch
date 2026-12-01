import type { Story } from "@ladle/react";
import { Button } from "@/components/ui/button";
import { CommandError } from "@/lib/tauri";
import { toast } from "@/lib/toast";

export default { title: "Toasts" };

export const Toasts: Story = () => (
  <div className="flex flex-wrap gap-2">
    <Button onClick={() => toast.success("Switched to Anthropic")}>
      Success
    </Button>
    <Button variant="secondary" onClick={() => toast.info("Proxy restarted")}>
      Info
    </Button>
    <Button
      variant="outline"
      onClick={() => toast.warning("Live config was edited outside the app")}
    >
      Warning
    </Button>
    <Button
      variant="destructive"
      onClick={() =>
        toast.error("Failed to switch provider", {
          error: new CommandError("provider.not_found", "Provider not found"),
        })
      }
    >
      Error with code
    </Button>
  </div>
);
