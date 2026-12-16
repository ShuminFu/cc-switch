import { useTranslation } from "react-i18next";
import { Check, FolderCog, Plus, X } from "lucide-react";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { cn } from "@/lib/utils";
import type { Profile, ProfileScope } from "@/lib/api/profiles";
import { hasScopeSnapshot, scopePreview } from "./scope";

/**
 * Searchable list inside the ProfileSwitcher popover. A separate lazy chunk
 * (CCS-094): cmdk is not needed until the popover first opens.
 */
export function ProfileSwitcherMenu({
  profiles,
  currentId,
  scope,
  providerName,
  onApply,
  onCreate,
  onClear,
  onManage,
}: {
  profiles: Profile[];
  currentId: string | null;
  scope: ProfileScope;
  providerName: (id: string) => string;
  onApply: (id: string) => void;
  onCreate: () => void;
  onClear: () => void;
  onManage: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Command label={t("profiles.searchPlaceholder")}>
      <CommandInput placeholder={t("profiles.searchPlaceholder")} />
      <CommandList>
        <CommandEmpty>{t("profiles.empty")}</CommandEmpty>
        {profiles.length > 0 && (
          <CommandGroup>
            {profiles.map((profile) => (
              <CommandItem
                key={profile.id}
                value={profile.id}
                keywords={[profile.name]}
                onSelect={() => onApply(profile.id)}
              >
                <Check
                  className={cn(
                    "mr-2 h-4 w-4 shrink-0",
                    currentId === profile.id ? "opacity-100" : "opacity-0",
                  )}
                />
                <span className="truncate">{profile.name}</span>
                {!hasScopeSnapshot(profile, scope) ? (
                  <span className="ml-auto shrink-0 pl-2 text-xs text-muted-foreground">
                    {t("profiles.noSnapshotForScope")}
                  </span>
                ) : (
                  <ProfileScopePreview
                    preview={scopePreview(profile, scope)}
                    providerName={providerName}
                  />
                )}
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        <div className="mx-1 my-1 h-px bg-border" />
        <CommandGroup>
          <CommandItem
            value="__create__"
            keywords={[t("profiles.createFromCurrent")]}
            onSelect={onCreate}
          >
            <Plus className="mr-2 h-4 w-4 shrink-0" />
            {t("profiles.createFromCurrent")}
          </CommandItem>
          {currentId && (
            <CommandItem
              value="__clear__"
              keywords={[t("profiles.none")]}
              onSelect={onClear}
            >
              <X className="mr-2 h-4 w-4 shrink-0" />
              {t("profiles.none")}
            </CommandItem>
          )}
          {profiles.length > 0 && (
            <CommandItem
              value="__manage__"
              keywords={[t("profiles.manage")]}
              onSelect={onManage}
            >
              <FolderCog className="mr-2 h-4 w-4 shrink-0" />
              {t("profiles.manage")}
            </CommandItem>
          )}
        </CommandGroup>
      </CommandList>
    </Command>
  );
}

/** "→ Provider · 3 MCP": what applying the profile switches to (FE-PROV-40). */
function ProfileScopePreview({
  preview,
  providerName,
}: {
  preview: ReturnType<typeof scopePreview>;
  providerName: (id: string) => string;
}) {
  const { t } = useTranslation();
  const parts: string[] = [];
  if (preview.providerId) parts.push(providerName(preview.providerId));
  if (preview.mcpCount !== null) {
    parts.push(
      t("profiles.previewMcp", {
        defaultValue: "{{count}} MCP",
        count: preview.mcpCount,
      }),
    );
  }
  if (parts.length === 0) return null;
  const text = parts.join(" · ");
  return (
    <span
      className="ml-auto shrink-0 truncate pl-2 text-xs text-muted-foreground"
      title={t("profiles.previewTitle", {
        defaultValue: "Applying activates: {{summary}}",
        summary: text,
      })}
      data-testid="profile-scope-preview"
    >
      → {text}
    </span>
  );
}
