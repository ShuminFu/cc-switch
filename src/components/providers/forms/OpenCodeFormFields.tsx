import { IconButton } from "@/components/ui/icon-button";
import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Download, Plus, Trash2, ChevronRight, Loader2 } from "lucide-react";
import { ApiKeySection, ModelDropdown } from "./shared";
import { opencodeNpmPackages } from "@/config/opencodeProviderPresets";
import { cn } from "@/lib/utils";
import {
  getModelExtraFields,
  OPENCODE_HEADER_DRAFT_PREFIX,
} from "./helpers/opencodeFormUtils";
import {
  ModelIdInput,
  ExtraOptionKeyInput,
  ModelOptionKeyInput,
} from "./OpenCodeKeyInputs";
import {
  OpenCodeFormFieldsProps,
  useOpenCodeFormFieldsState,
} from "./useOpenCodeFormFieldsState";
import { OpenCodeExtraOptions } from "./OpenCodeExtraOptions";

export function OpenCodeFormFields(props: OpenCodeFormFieldsProps) {
  const {
    npm,
    onNpmChange,
    apiKey,
    onApiKeyChange,
    category,
    shouldShowApiKeyLink,
    websiteUrl,
    isPartner,
    partnerPromotionKey,
    baseUrl,
    onBaseUrlChange,
    headers,
    models,
    extraOptions,
  } = props;
  const { t } = useTranslation();
  const {
    fetchedModels,
    isFetchingModels,
    extraOptionsOpen,
    setExtraOptionsOpen,
    handleFetchModels,
    expandedModels,
    toggleModelExpand,
    handleAddModel,
    handleRemoveModel,
    handleModelIdChange,
    handleModelNameChange,
    handleModelLimitChange,
    handleAddHeader,
    handleRemoveHeader,
    handleHeaderKeyChange,
    handleHeaderValueChange,
    handleAddModelOption,
    handleRemoveModelOption,
    handleModelOptionKeyChange,
    handleModelOptionValueChange,
    handleAddModelExtraField,
    handleRemoveModelExtraField,
    handleModelExtraFieldKeyChange,
    handleModelExtraFieldValueChange,
    handleAddExtraOption,
    handleRemoveExtraOption,
    handleExtraOptionKeyChange,
    handleExtraOptionValueChange,
  } = useOpenCodeFormFieldsState(props);

  return (
    <>
      {/* NPM Package Selector */}
      <div className="space-y-2">
        <FormLabel htmlFor="opencode-npm">{t("opencode.npmPackage")}</FormLabel>
        <Select value={npm} onValueChange={onNpmChange}>
          <SelectTrigger id="opencode-npm">
            <SelectValue placeholder={t("opencode.selectPackage")} />
          </SelectTrigger>
          <SelectContent>
            {opencodeNpmPackages.map((pkg) => (
              <SelectItem key={pkg.value} value={pkg.value}>
                {pkg.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <p className="text-xs text-muted-foreground">
          {t("opencode.npmPackageHint")}
        </p>
      </div>

      {/* API Key */}
      <ApiKeySection
        value={apiKey}
        onChange={onApiKeyChange}
        category={category}
        shouldShowLink={shouldShowApiKeyLink}
        websiteUrl={websiteUrl}
        isPartner={isPartner}
        partnerPromotionKey={partnerPromotionKey}
      />

      {/* Base URL */}
      <div className="space-y-2">
        <FormLabel htmlFor="opencode-baseurl">
          {t("opencode.baseUrl")}
        </FormLabel>
        <Input
          id="opencode-baseurl"
          value={baseUrl}
          onChange={(e) => onBaseUrlChange(e.target.value)}
          placeholder="https://api.example.com/v1"
        />
        <p className="text-xs text-muted-foreground">
          {t("opencode.baseUrlHint")}
        </p>
      </div>

      {/* Headers Editor */}
      <div className="space-y-2 border-l border-border-default pl-3">
        <div className="flex items-start justify-between gap-3">
          <div className="max-w-3xl space-y-1">
            <FormLabel>{t("opencode.headers")}</FormLabel>
            <p className="text-xs text-muted-foreground">
              {t("opencode.headersHint")}
            </p>
          </div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={handleAddHeader}
            aria-label={t("opencode.addHeader")}
            className="h-7 gap-1"
          >
            <Plus className="h-3.5 w-3.5" />
            {t("opencode.addHeader")}
          </Button>
        </div>

        <div className="max-w-3xl">
          {Object.keys(headers).length === 0 ? (
            <p className="text-sm text-muted-foreground py-1">
              {t("opencode.noHeaders")}
            </p>
          ) : (
            <div className="space-y-2">
              <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
                <span className="flex-1">{t("opencode.headerName")}</span>
                <span className="flex-1">{t("opencode.headerValue")}</span>
                <span className="w-9" />
              </div>
              {Object.entries(headers).map(([key, value]) => (
                <div key={key} className="flex items-center gap-2">
                  <ExtraOptionKeyInput
                    optionKey={key}
                    onChange={(newKey) => handleHeaderKeyChange(key, newKey)}
                    placeholder={t("opencode.headerNamePlaceholder")}
                    placeholderPrefixes={[OPENCODE_HEADER_DRAFT_PREFIX]}
                  />
                  <Input
                    aria-label={t("a11y.valueFor", { name: key })}
                    value={value}
                    onChange={(e) =>
                      handleHeaderValueChange(key, e.target.value)
                    }
                    placeholder={t("opencode.headerValuePlaceholder")}
                    className="flex-1"
                  />
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => handleRemoveHeader(key)}
                    aria-label={t("opencode.removeHeader")}
                    className="h-9 w-9 text-muted-foreground hover:text-destructive"
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>

      <OpenCodeExtraOptions
        extraOptionsOpen={extraOptionsOpen}
        setExtraOptionsOpen={setExtraOptionsOpen}
        handleAddExtraOption={handleAddExtraOption}
        handleRemoveExtraOption={handleRemoveExtraOption}
        handleExtraOptionKeyChange={handleExtraOptionKeyChange}
        handleExtraOptionValueChange={handleExtraOptionValueChange}
        extraOptions={extraOptions}
      />

      {/* Models Editor */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <FormLabel>{t("opencode.models")}</FormLabel>
          <div className="flex gap-1">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={handleFetchModels}
              disabled={isFetchingModels}
              className="h-7 gap-1"
            >
              {isFetchingModels ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              {t("providerForm.fetchModels")}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={handleAddModel}
              className="h-7 gap-1"
            >
              <Plus className="h-3.5 w-3.5" />
              {t("opencode.addModel")}
            </Button>
          </div>
        </div>

        {Object.keys(models).length === 0 ? (
          <p className="text-sm text-muted-foreground py-2">
            {t("opencode.noModels")}
          </p>
        ) : (
          <div className="space-y-2">
            <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
              <span className="w-9" />
              <span className="flex-1">{t("opencode.modelId")}</span>
              <span className="flex-1">{t("opencode.modelName")}</span>
              <span className="w-9" />
            </div>
            {Object.entries(models).map(([key, model]) => (
              <div key={key} className="space-y-2">
                {/* Model row */}
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => toggleModelExpand(key)}
                    aria-label={t("opencode.toggleModelDetails")}
                    className="h-9 w-9 shrink-0"
                  >
                    <ChevronRight
                      className={cn(
                        "h-4 w-4 transition-transform",
                        expandedModels.has(key) && "rotate-90",
                      )}
                    />
                  </Button>
                  <div className="flex gap-1 flex-1">
                    <ModelIdInput
                      modelId={key}
                      onChange={(newId) => handleModelIdChange(key, newId)}
                      placeholder={t("opencode.modelId")}
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => handleModelIdChange(key, id)}
                      />
                    )}
                  </div>
                  <Input
                    aria-label={t("opencode.modelName")}
                    value={model.name}
                    onChange={(e) => handleModelNameChange(key, e.target.value)}
                    placeholder={t("opencode.modelName")}
                    className="flex-1"
                  />
                  <Button
                    aria-label={t("a11y.delete")}
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => handleRemoveModel(key)}
                    className="h-9 w-9 text-muted-foreground hover:text-destructive"
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>

                {/* Expanded model details */}
                {expandedModels.has(key) && (
                  <div className="ml-9 pl-4 border-l-2 border-muted space-y-3">
                    {/* Token limits (model.limit) */}
                    <div className="space-y-2">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t("opencode.modelLimits")}
                      </span>
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                        <div className="space-y-1">
                          <FormLabel
                            htmlFor={`opencode-${key}-limit-context`}
                            className="text-xs text-muted-foreground"
                          >
                            {t("opencode.limitContext")}
                          </FormLabel>
                          <Input
                            id={`opencode-${key}-limit-context`}
                            type="number"
                            min={0}
                            step={1}
                            value={model.limit?.context ?? ""}
                            onChange={(e) =>
                              handleModelLimitChange(
                                key,
                                "context",
                                e.target.value,
                              )
                            }
                            placeholder="1048576"
                          />
                        </div>
                        <div className="space-y-1">
                          <FormLabel
                            htmlFor={`opencode-${key}-limit-output`}
                            className="text-xs text-muted-foreground"
                          >
                            {t("opencode.limitOutput")}
                          </FormLabel>
                          <Input
                            id={`opencode-${key}-limit-output`}
                            type="number"
                            min={0}
                            step={1}
                            value={model.limit?.output ?? ""}
                            onChange={(e) =>
                              handleModelLimitChange(
                                key,
                                "output",
                                e.target.value,
                              )
                            }
                            placeholder="131072"
                          />
                        </div>
                      </div>
                    </div>

                    {/* Model Properties (extra fields like variants, cost) */}
                    <div className="space-y-2">
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t("opencode.modelExtraFields")}
                        </span>
                        <IconButton
                          label={t("a11y.add")}
                          variant="ghost"
                          size="sm"
                          onClick={() => handleAddModelExtraField(key)}
                          className="h-6 px-2 gap-1"
                        >
                          <Plus className="h-3 w-3" />
                        </IconButton>
                      </div>
                      {Object.keys(getModelExtraFields(model)).length === 0 ? (
                        <p className="text-xs text-muted-foreground py-1">
                          {t("opencode.noModelExtraFields")}
                        </p>
                      ) : (
                        Object.entries(getModelExtraFields(model)).map(
                          ([fKey, fValue]) => (
                            <div key={fKey} className="flex items-center gap-2">
                              <ModelOptionKeyInput
                                optionKey={fKey}
                                onChange={(newKey) =>
                                  handleModelExtraFieldKeyChange(
                                    key,
                                    fKey,
                                    newKey,
                                  )
                                }
                                placeholder={t(
                                  "opencode.modelExtraFieldKeyPlaceholder",
                                )}
                              />
                              <Input
                                aria-label={t("a11y.valueFor", { name: fKey })}
                                value={fValue}
                                onChange={(e) =>
                                  handleModelExtraFieldValueChange(
                                    key,
                                    fKey,
                                    e.target.value,
                                  )
                                }
                                placeholder={t(
                                  "opencode.modelOptionValuePlaceholder",
                                )}
                                className="flex-1"
                              />
                              <Button
                                aria-label={t("a11y.delete")}
                                type="button"
                                variant="ghost"
                                size="icon"
                                onClick={() =>
                                  handleRemoveModelExtraField(key, fKey)
                                }
                                className="h-9 w-9 text-muted-foreground hover:text-destructive"
                              >
                                <Trash2 className="h-4 w-4" />
                              </Button>
                            </div>
                          ),
                        )
                      )}
                    </div>

                    {/* SDK Options (model.options) */}
                    <div className="space-y-2">
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t("opencode.sdkOptions")}
                        </span>
                        <IconButton
                          label={t("a11y.add")}
                          variant="ghost"
                          size="sm"
                          onClick={() => handleAddModelOption(key)}
                          className="h-6 px-2 gap-1"
                        >
                          <Plus className="h-3 w-3" />
                        </IconButton>
                      </div>
                      {Object.keys(model.options || {}).length === 0 ? (
                        <p className="text-xs text-muted-foreground py-1">
                          {t("opencode.noModelOptions")}
                        </p>
                      ) : (
                        Object.entries(model.options || {}).map(
                          ([optKey, optValue]) => (
                            <div
                              key={optKey}
                              className="flex items-center gap-2"
                            >
                              <ModelOptionKeyInput
                                optionKey={optKey}
                                onChange={(newKey) =>
                                  handleModelOptionKeyChange(
                                    key,
                                    optKey,
                                    newKey,
                                  )
                                }
                                placeholder={t(
                                  "opencode.modelOptionKeyPlaceholder",
                                )}
                              />
                              <Input
                                aria-label={t("a11y.valueFor", {
                                  name: optKey,
                                })}
                                value={
                                  typeof optValue === "string"
                                    ? optValue
                                    : JSON.stringify(optValue)
                                }
                                onChange={(e) =>
                                  handleModelOptionValueChange(
                                    key,
                                    optKey,
                                    e.target.value,
                                  )
                                }
                                placeholder={t(
                                  "opencode.modelOptionValuePlaceholder",
                                )}
                                className="flex-1"
                              />
                              <Button
                                aria-label={t("a11y.delete")}
                                type="button"
                                variant="ghost"
                                size="icon"
                                onClick={() =>
                                  handleRemoveModelOption(key, optKey)
                                }
                                className="h-9 w-9 text-muted-foreground hover:text-destructive"
                              >
                                <Trash2 className="h-4 w-4" />
                              </Button>
                            </div>
                          ),
                        )
                      )}
                    </div>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}

        <p className="text-xs text-muted-foreground">
          {t("opencode.modelsHint")}
        </p>
      </div>
    </>
  );
}
