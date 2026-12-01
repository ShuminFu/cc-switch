/**
 * The searchable profile list of ProfileSwitcher. A separate chunk, loaded
 * when the popover opens, so `cmdk` stays out of the startup bundle
 * (CCS-1104).
 */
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
import { hasScopeSnapshot } from "./scope";

export interface ProfileSwitcherMenuProps {
  profiles: Profile[];
  currentId: string | null;
  scope: ProfileScope;
  onApply: (id: string) => void;
  onCreate: () => void;
  onClear: () => void;
  onManage: () => void;
}

export default function ProfileSwitcherMenu({
  profiles,
  currentId,
  scope,
  onApply,
  onCreate,
  onClear,
  onManage,
}: ProfileSwitcherMenuProps) {
  const { t } = useTranslation();
  return (
    <Command>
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
                {!hasScopeSnapshot(profile, scope) && (
                  <span className="ml-auto shrink-0 pl-2 text-xs text-muted-foreground">
                    {t("profiles.noSnapshotForScope")}
                  </span>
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
