import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useReadOmoLocalFile, useReadOmoSlimLocalFile } from "@/lib/query/omo";
import {
  OMO_BUILTIN_AGENTS,
  OMO_BUILTIN_CATEGORIES,
  OMO_SLIM_BUILTIN_AGENTS,
} from "@/types/omo";
import {
  BUILTIN_AGENT_KEYS,
  BUILTIN_AGENT_KEYS_SLIM,
  BUILTIN_CATEGORY_KEYS,
  collectCustomModels,
  fillRecommended,
  mergeCustomModelsIntoStore,
  type AdvancedScope,
  type CustomModelItem,
  type ModelOption,
  type OmoStore,
} from "./omoModelStore";

type Flags = Record<string, boolean>;
type Drafts = Record<string, string>;

/** Per-scope advanced-JSON drafts and open editors. */
function useAdvancedEditors() {
  const [expanded, setExpanded] = useState<Record<AdvancedScope, Flags>>({
    agent: {},
    category: {},
  });
  const [drafts, setDrafts] = useState<Record<AdvancedScope, Drafts>>({
    agent: {},
    category: {},
  });

  const setDraft = useCallback(
    (scope: AdvancedScope, key: string, value: string) =>
      setDrafts((prev) => ({
        ...prev,
        [scope]: { ...prev[scope], [key]: value },
      })),
    [],
  );

  const removeDraft = useCallback((scope: AdvancedScope, key: string) => {
    setDrafts((prev) => {
      const copied = { ...prev[scope] };
      delete copied[key];
      return { ...prev, [scope]: copied };
    });
  }, []);

  /** Opening an editor seeds its draft from the stored advanced fields. */
  const toggle = (scope: AdvancedScope, key: string, advStr: string) => {
    const willOpen = !(expanded[scope][key] ?? false);
    setExpanded((prev) => ({
      ...prev,
      [scope]: { ...prev[scope], [key]: willOpen },
    }));
    if (willOpen && drafts[scope][key] === undefined) {
      setDraft(scope, key, advStr);
    }
  };

  const clearDrafts = useCallback(
    () => setDrafts({ agent: {}, category: {} }),
    [],
  );

  return { expanded, drafts, setDraft, removeDraft, toggle, clearDrafts };
}

export interface UseOmoFormStateArgs {
  modelOptions: ModelOption[];
  modelVariantsMap: Record<string, string[]>;
  agents: OmoStore;
  onAgentsChange: (agents: OmoStore) => void;
  categories: OmoStore;
  onCategoriesChange?: (categories: OmoStore) => void;
  onOtherFieldsStrChange: (value: string) => void;
  isSlim: boolean;
}

/**
 * State of the OMO form (CCS-1211): custom rows, section toggles, advanced
 * editors, local-file import and "fill recommended".
 */
export function useOmoFormState({
  modelOptions,
  modelVariantsMap,
  agents,
  onAgentsChange,
  categories,
  onCategoriesChange,
  onOtherFieldsStrChange,
  isSlim,
}: UseOmoFormStateArgs) {
  const { t } = useTranslation();
  const builtinAgentDefs = isSlim
    ? OMO_SLIM_BUILTIN_AGENTS
    : OMO_BUILTIN_AGENTS;
  const builtinAgentKeys = isSlim
    ? BUILTIN_AGENT_KEYS_SLIM
    : BUILTIN_AGENT_KEYS;

  const [open, setOpen] = useState({
    main: true,
    sub: true,
    categories: true,
    other: false,
  });
  const toggleSection = (section: keyof typeof open) =>
    setOpen((prev) => ({ ...prev, [section]: !prev[section] }));

  const editors = useAdvancedEditors();

  const [customAgents, setCustomAgents] = useState<CustomModelItem[]>(() =>
    collectCustomModels(agents, builtinAgentKeys),
  );
  const [customCategories, setCustomCategories] = useState<CustomModelItem[]>(
    () => collectCustomModels(categories, BUILTIN_CATEGORY_KEYS),
  );

  useEffect(() => {
    setCustomAgents(collectCustomModels(agents, builtinAgentKeys));
  }, [agents, builtinAgentKeys]);

  useEffect(() => {
    setCustomCategories(collectCustomModels(categories, BUILTIN_CATEGORY_KEYS));
  }, [categories]);

  const scope = (s: AdvancedScope) => {
    const isAgent = s === "agent";
    const store = isAgent ? agents : categories;
    const setStore = isAgent ? onAgentsChange : onCategoriesChange!;
    const customs = isAgent ? customAgents : customCategories;
    const setCustoms = isAgent ? setCustomAgents : setCustomCategories;
    const builtinKeys = isAgent ? builtinAgentKeys : BUILTIN_CATEGORY_KEYS;
    /** Updates the custom rows and writes them through to the store. */
    const commitCustoms = (next: CustomModelItem[]) => {
      setCustoms(next);
      if (!isAgent && !onCategoriesChange) return;
      setStore(
        mergeCustomModelsIntoStore(store, builtinKeys, next, modelVariantsMap),
      );
    };
    const addCustom = () => {
      setCustoms((prev) => [...prev, { key: "", model: "", sourceKey: "" }]);
      setOpen((prev) => ({ ...prev, [isAgent ? "sub" : "categories"]: true }));
    };
    return { store, setStore, customs, commitCustoms, addCustom };
  };

  const handleFillAllRecommended = () => {
    if (modelOptions.length === 0) {
      toast.warning(t("omo.noEnabledModelsWarning"));
      return;
    }

    const agentResult = fillRecommended(agents, builtinAgentDefs, modelOptions);
    onAgentsChange(agentResult.store);
    let filled = agentResult.filled;
    let alreadySet = agentResult.alreadySet;
    const unmatchedExamples = [...agentResult.unmatched];

    if (!isSlim && onCategoriesChange) {
      const catResult = fillRecommended(
        categories,
        OMO_BUILTIN_CATEGORIES,
        modelOptions,
      );
      onCategoriesChange(catResult.store);
      filled += catResult.filled;
      alreadySet += catResult.alreadySet;
      unmatchedExamples.push(...catResult.unmatched);
    }

    const unmatched = unmatchedExamples.length;
    const exampleNames = unmatchedExamples.slice(0, 3).join(", ");
    const examples = unmatched > 3 ? `${exampleNames}…` : exampleNames;

    if (filled > 0 && unmatched === 0) {
      toast.success(t("omo.fillRecommendedSuccess", { count: filled }));
    } else if (filled > unmatched) {
      toast.success(t("omo.fillRecommendedPartial", { filled, unmatched }));
    } else if (filled > 0) {
      toast.warning(
        t("omo.fillRecommendedMostlyUnmatched", {
          filled,
          unmatched,
          examples,
        }),
      );
    } else if (alreadySet > 0 && unmatched === 0) {
      toast.info(t("omo.fillRecommendedAllSet"));
    } else {
      toast.warning(t("omo.fillRecommendedNoMatch", { examples }));
    }
  };

  const readLocalFile = useReadOmoLocalFile();
  const readSlimLocalFile = useReadOmoSlimLocalFile();
  const [localFilePath, setLocalFilePath] = useState<string | null>(null);
  const { clearDrafts } = editors;

  const handleImportFromLocal = useCallback(async () => {
    try {
      const data = isSlim
        ? await readSlimLocalFile.mutateAsync()
        : await readLocalFile.mutateAsync();
      const importedAgents = (data.agents as OmoStore | undefined) || {};
      const importedCategories =
        (data.categories as OmoStore | undefined) || {};

      onAgentsChange(importedAgents);
      if (!isSlim && onCategoriesChange) {
        onCategoriesChange(importedCategories);
      }
      onOtherFieldsStrChange(
        data.otherFields ? JSON.stringify(data.otherFields, null, 2) : "",
      );
      clearDrafts();
      setCustomAgents(collectCustomModels(importedAgents, builtinAgentKeys));
      if (!isSlim) {
        setCustomCategories(
          collectCustomModels(importedCategories, BUILTIN_CATEGORY_KEYS),
        );
      }
      setLocalFilePath(data.filePath);
      toast.success(t("omo.importLocalReplaceSuccess"));
    } catch (err) {
      toast.error(t("omo.importLocalFailed", { error: String(err) }));
    }
  }, [
    isSlim,
    builtinAgentKeys,
    readLocalFile,
    readSlimLocalFile,
    onAgentsChange,
    onCategoriesChange,
    onOtherFieldsStrChange,
    clearDrafts,
    t,
  ]);

  return {
    builtinAgentDefs,
    open,
    toggleSection,
    editors,
    customAgents,
    customCategories,
    scope,
    handleFillAllRecommended,
    handleImportFromLocal,
    importPending: readLocalFile.isPending,
    localFilePath,
  };
}
