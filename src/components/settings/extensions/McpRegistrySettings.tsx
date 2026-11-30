import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Library } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/lib/toast";
import { mcpRegistryApi } from "@/lib/api/mcpRegistry";

const urlKey = ["mcp", "registryUrl"] as const;

/** PL-12: where the MCP registry list is downloaded from. */
export function McpRegistrySettings() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: saved } = useQuery({
    queryKey: urlKey,
    queryFn: () => mcpRegistryApi.getUrl(),
  });
  const [value, setValue] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => setValue(saved ?? ""), [saved]);

  const save = async () => {
    setSaving(true);
    try {
      const url = value.trim() || null;
      await mcpRegistryApi.setUrl(url);
      queryClient.setQueryData(urlKey, url);
      await queryClient.invalidateQueries({ queryKey: ["mcp", "registry"] });
      toast.success(t("settings.extensions.registry.saved"));
    } catch (e) {
      toast.error(t("common.error"), { description: String(e) });
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="space-y-2" data-setting-id="mcpRegistryUrl">
      <div className="flex items-center gap-2">
        <Library className="size-4 text-violet-500" />
        <h4 className="text-sm font-medium">
          {t("settings.extensions.registry.title")}
        </h4>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.extensions.registry.description")}
      </p>
      <div className="flex gap-2">
        <Input
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder="https://example.com/mcp-registry.json"
          aria-label={t("settings.extensions.registry.title")}
        />
        <Button
          size="sm"
          onClick={save}
          disabled={saving || value.trim() === (saved ?? "")}
        >
          {t("common.save")}
        </Button>
      </div>
    </section>
  );
}
