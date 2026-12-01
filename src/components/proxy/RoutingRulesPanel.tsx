import { useEffect, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import {
  DndContext,
  KeyboardSensor,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  arrayMove,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import {
  ArrowDown,
  ArrowUp,
  GripVertical,
  Loader2,
  Plus,
  Save,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { useProvidersQuery } from "@/lib/query/queries";
import type { AppId } from "@/lib/api";
import {
  proxyToolsApi,
  type RoutingConditions,
  type RoutingRule,
} from "@/lib/api/proxyTools";
import { extractErrorMessage } from "@/utils/errorUtils";

const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

/** Rule list keys: new rules get a temporary client id until saved. */
interface DraftRule extends RoutingRule {
  key: string;
}

let draftCounter = 0;
const draftKey = () => `draft-${++draftCounter}`;

const emptyConditions = (): RoutingConditions => ({
  modelGlob: null,
  minBodyBytes: null,
  maxBodyBytes: null,
  stream: null,
  hasTools: null,
  timeWindow: null,
  project: null,
  sessionId: null,
});

/** Move one rule (drag-and-drop or the arrow buttons). */
export function reorderRules<T>(rules: T[], from: number, to: number): T[] {
  if (from === to || from < 0 || to < 0 || to >= rules.length) return rules;
  return arrayMove(rules, from, to);
}

const kbToBytes = (value: string): number | null => {
  const kb = Number(value);
  return value.trim() === "" || !Number.isFinite(kb) || kb < 0
    ? null
    : Math.round(kb * 1024);
};

const bytesToKb = (bytes: number | null) =>
  bytes == null ? "" : String(Math.round((bytes / 1024) * 100) / 100);

const triState = (value: boolean | null) =>
  value == null ? "any" : value ? "yes" : "no";
const fromTriState = (value: string): boolean | null =>
  value === "any" ? null : value === "yes";

interface RowProps {
  rule: DraftRule;
  index: number;
  count: number;
  providers: { id: string; name: string }[];
  onChange: (next: DraftRule) => void;
  onRemove: () => void;
  onMove: (to: number) => void;
}

function SortableRuleRow({
  rule,
  index,
  count,
  providers,
  onChange,
  onRemove,
  onMove,
}: RowProps) {
  const { t } = useTranslation();
  const {
    setNodeRef,
    attributes,
    listeners,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: rule.key });
  const style: CSSProperties = {
    transform: CSS.Transform.toString(transform),
    transition,
    opacity: isDragging ? 0.6 : 1,
  };
  const c = rule.conditions;
  const setConditions = (patch: Partial<RoutingConditions>) =>
    onChange({ ...rule, conditions: { ...c, ...patch } });
  const label = rule.name || t("proxyTools.routing.untitled");

  return (
    <li
      ref={setNodeRef}
      style={style}
      className="rounded-lg border border-border/60 bg-background p-3 space-y-3"
      data-testid="routing-rule"
    >
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="cursor-grab text-muted-foreground"
          aria-label={t("proxyTools.routing.dragHandle", { name: label })}
          {...attributes}
          {...listeners}
        >
          <GripVertical className="h-4 w-4" />
        </button>
        <span className="text-xs font-mono text-muted-foreground w-6">
          #{index + 1}
        </span>
        <Input
          className="h-8 flex-1"
          value={rule.name}
          placeholder={t("proxyTools.routing.namePlaceholder")}
          aria-label={t("proxyTools.routing.name")}
          onChange={(e) => onChange({ ...rule, name: e.target.value })}
        />
        <Switch
          checked={rule.enabled}
          aria-label={t("proxyTools.routing.enabled", { name: label })}
          onCheckedChange={(enabled) => onChange({ ...rule, enabled })}
        />
        <Button
          variant="ghost"
          size="icon"
          disabled={index === 0}
          aria-label={t("proxyTools.routing.moveUp", { name: label })}
          onClick={() => onMove(index - 1)}
        >
          <ArrowUp className="h-4 w-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          disabled={index === count - 1}
          aria-label={t("proxyTools.routing.moveDown", { name: label })}
          onClick={() => onMove(index + 1)}
        >
          <ArrowDown className="h-4 w-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("proxyTools.routing.remove", { name: label })}
          onClick={onRemove}
        >
          <Trash2 className="h-4 w-4" />
        </Button>
      </div>
      <div className="grid grid-cols-1 gap-2 md:grid-cols-3">
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.modelGlob")}</span>
          <Input
            className="h-8"
            value={c.modelGlob ?? ""}
            placeholder="claude-*haiku*"
            onChange={(e) =>
              setConditions({ modelGlob: e.target.value || null })
            }
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.minSizeKb")}</span>
          <Input
            className="h-8"
            type="number"
            min={0}
            value={bytesToKb(c.minBodyBytes)}
            onChange={(e) =>
              setConditions({ minBodyBytes: kbToBytes(e.target.value) })
            }
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.maxSizeKb")}</span>
          <Input
            className="h-8"
            type="number"
            min={0}
            value={bytesToKb(c.maxBodyBytes)}
            onChange={(e) =>
              setConditions({ maxBodyBytes: kbToBytes(e.target.value) })
            }
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.stream")}</span>
          <select
            className={selectClass + " w-full"}
            value={triState(c.stream)}
            onChange={(e) =>
              setConditions({ stream: fromTriState(e.target.value) })
            }
          >
            <option value="any">{t("proxyTools.routing.any")}</option>
            <option value="yes">{t("proxyTools.routing.yes")}</option>
            <option value="no">{t("proxyTools.routing.no")}</option>
          </select>
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.hasTools")}</span>
          <select
            className={selectClass + " w-full"}
            value={triState(c.hasTools)}
            onChange={(e) =>
              setConditions({ hasTools: fromTriState(e.target.value) })
            }
          >
            <option value="any">{t("proxyTools.routing.any")}</option>
            <option value="yes">{t("proxyTools.routing.yes")}</option>
            <option value="no">{t("proxyTools.routing.no")}</option>
          </select>
        </label>
        <div className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.timeWindow")}</span>
          <div className="flex items-center gap-1">
            <Input
              className="h-8"
              type="time"
              aria-label={t("proxyTools.routing.timeStart")}
              value={c.timeWindow?.start ?? ""}
              onChange={(e) =>
                setConditions({
                  timeWindow: e.target.value
                    ? { start: e.target.value, end: c.timeWindow?.end ?? "" }
                    : null,
                })
              }
            />
            <span>–</span>
            <Input
              className="h-8"
              type="time"
              aria-label={t("proxyTools.routing.timeEnd")}
              value={c.timeWindow?.end ?? ""}
              onChange={(e) =>
                setConditions({
                  timeWindow: c.timeWindow
                    ? { ...c.timeWindow, end: e.target.value }
                    : null,
                })
              }
            />
          </div>
        </div>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.project")}</span>
          <Input
            className="h-8"
            value={c.project ?? ""}
            placeholder={t("proxyTools.routing.projectPlaceholder")}
            onChange={(e) => setConditions({ project: e.target.value || null })}
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.sessionId")}</span>
          <Input
            className="h-8"
            value={c.sessionId ?? ""}
            placeholder="ci-*"
            onChange={(e) =>
              setConditions({ sessionId: e.target.value || null })
            }
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("proxyTools.routing.target")}</span>
          <select
            className={selectClass + " w-full"}
            value={rule.targetProviderId}
            aria-label={t("proxyTools.routing.targetFor", { name: label })}
            onChange={(e) =>
              onChange({ ...rule, targetProviderId: e.target.value })
            }
          >
            <option value="">{t("proxyTools.routing.chooseProvider")}</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
        <label className="space-y-1 text-xs md:col-span-2">
          <span>{t("proxyTools.routing.modelRewrite")}</span>
          <Input
            className="h-8"
            value={rule.modelRewrite ?? ""}
            placeholder={t("proxyTools.routing.modelRewritePlaceholder")}
            onChange={(e) =>
              onChange({ ...rule, modelRewrite: e.target.value || null })
            }
          />
        </label>
      </div>
    </li>
  );
}

/** PX-02: ordered routing rules of one app (drag to reorder). */
export function RoutingRulesPanel({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: ["proxyTools", "routingRules", appType],
    queryFn: () => proxyToolsApi.getRoutingRules(appType),
  });
  const { data: providerData } = useProvidersQuery(appType);
  const providers = Object.values(providerData?.providers ?? {}).map((p) => ({
    id: p.id,
    name: p.name,
  }));
  const [rules, setRules] = useState<DraftRule[]>([]);

  useEffect(() => {
    setRules((data ?? []).map((r) => ({ ...r, key: r.id || draftKey() })));
  }, [data]);

  const save = useMutation({
    mutationFn: (next: DraftRule[]) =>
      proxyToolsApi.saveRoutingRules(
        appType,
        next.map(
          (d): RoutingRule => ({
            id: d.id,
            name: d.name.trim(),
            enabled: d.enabled,
            conditions: d.conditions,
            targetProviderId: d.targetProviderId,
            modelRewrite: d.modelRewrite,
          }),
        ),
      ),
    onSuccess: (saved) => {
      queryClient.setQueryData(["proxyTools", "routingRules", appType], saved);
      toast.success(t("proxyTools.routing.saved"));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );

  const onDragEnd = ({ active, over }: DragEndEvent) => {
    if (!over || active.id === over.id) return;
    setRules((current) =>
      reorderRules(
        current,
        current.findIndex((r) => r.key === active.id),
        current.findIndex((r) => r.key === over.id),
      ),
    );
  };

  const addRule = () =>
    setRules((current) => [
      ...current,
      {
        key: draftKey(),
        id: "",
        name: "",
        enabled: true,
        conditions: emptyConditions(),
        targetProviderId: providers[0]?.id ?? "",
        modelRewrite: null,
      },
    ]);

  const invalid = rules.some((r) => !r.name.trim() || !r.targetProviderId);

  return (
    <div className="space-y-3">
      <p className="text-xs text-muted-foreground">
        {t("proxyTools.routing.description")}
      </p>
      {rules.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("proxyTools.routing.empty")}
        </p>
      ) : (
        <DndContext
          sensors={sensors}
          collisionDetection={closestCenter}
          onDragEnd={onDragEnd}
        >
          <SortableContext
            items={rules.map((r) => r.key)}
            strategy={verticalListSortingStrategy}
          >
            <ol className="space-y-2">
              {rules.map((rule, index) => (
                <SortableRuleRow
                  key={rule.key}
                  rule={rule}
                  index={index}
                  count={rules.length}
                  providers={providers}
                  onChange={(next) =>
                    setRules((current) =>
                      current.map((r) => (r.key === rule.key ? next : r)),
                    )
                  }
                  onRemove={() =>
                    setRules((current) =>
                      current.filter((r) => r.key !== rule.key),
                    )
                  }
                  onMove={(to) =>
                    setRules((current) => reorderRules(current, index, to))
                  }
                />
              ))}
            </ol>
          </SortableContext>
        </DndContext>
      )}
      <div className="flex items-center gap-2">
        <Button variant="outline" size="sm" onClick={addRule}>
          <Plus className="mr-1 h-4 w-4" />
          {t("proxyTools.routing.add")}
        </Button>
        <Button
          size="sm"
          disabled={invalid || save.isPending}
          onClick={() => save.mutate(rules)}
        >
          {save.isPending ? (
            <Loader2 className="mr-1 h-4 w-4 animate-spin" />
          ) : (
            <Save className="mr-1 h-4 w-4" />
          )}
          {t("common.save")}
        </Button>
        {invalid && (
          <span className="text-xs text-amber-600">
            {t("proxyTools.routing.incomplete")}
          </span>
        )}
      </div>
    </div>
  );
}
