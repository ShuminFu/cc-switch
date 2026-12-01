import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Form,
  FormControl,
  FormField,
  FormItem,
  FormLabel,
  FormMessage,
} from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import JsonEditor from "@/components/JsonEditor";
import { BasicFormFields } from "./BasicFormFields";
import { CodexFormFields } from "./CodexFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  GrokBuildProviderFormProps,
  grokPresetEntries,
  useGrokBuildFormState,
} from "./useGrokBuildFormState";

export function GrokBuildProviderForm(props: GrokBuildProviderFormProps) {
  const {
    providerId,
    submitLabel,
    onCancel,
    initialData,
    showButtons = true,
  } = props;
  const { t } = useTranslation();
  const {
    isDarkMode,
    selectedPresetId,
    category,
    isPartner,
    partnerPromotionKey,
    profile,
    setProfile,
    upstreamModel,
    baseUrl,
    apiKey,
    apiBackend,
    setApiBackend,
    contextWindow,
    setContextWindow,
    rawConfig,
    apiFormat,
    anthropicAuthField,
    setAnthropicAuthField,
    impersonateClaudeCode,
    setImpersonateClaudeCode,
    maxOutputTokens,
    setMaxOutputTokens,
    codexChatReasoning,
    setCodexChatReasoning,
    promptCacheRouting,
    setPromptCacheRouting,
    isFullUrl,
    setIsFullUrl,
    customUserAgent,
    setCustomUserAgent,
    headersOverride,
    setHeadersOverride,
    bodyOverride,
    setBodyOverride,
    endpointAutoSelect,
    setEndpointAutoSelect,
    isEndpointModalOpen,
    setIsEndpointModalOpen,
    setDraftCustomEndpoints,
    form,
    isSubmitting,
    websiteUrl,
    dirtyTrackerProps,
    presetCategoryLabels,
    speedTestEndpoints,
    markRawConfigBehindFields,
    handlePresetChange,
    handleRawConfigChange,
    handleApiKeyChange,
    handleBaseUrlChange,
    handleUpstreamModelChange,
    handleApiFormatChange,
    handleSubmit,
    rawConfigError,
  } = useGrokBuildFormState(props);

  return (
    <Form {...form}>
      <form
        id="provider-form"
        {...dirtyTrackerProps}
        onSubmit={form.handleSubmit(handleSubmit)}
        className="space-y-6"
      >
        {!initialData && (
          <ProviderPresetSelector
            selectedPresetId={selectedPresetId}
            presetEntries={grokPresetEntries}
            presetCategoryLabels={presetCategoryLabels}
            onPresetChange={handlePresetChange}
            category={category}
          />
        )}

        <BasicFormFields />

        <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
          <FormItem>
            <FormLabel htmlFor="grokbuild-profile">
              {t("grokBuild.profile")}
            </FormLabel>
            <Input
              id="grokbuild-profile"
              value={profile}
              onChange={(event) => {
                const value = event.target.value;
                setProfile(value);
                markRawConfigBehindFields();
              }}
              placeholder="grok-4.5"
              autoComplete="off"
            />
          </FormItem>

          <FormItem>
            <FormLabel htmlFor="grokbuild-api-backend">
              {t("grokBuild.apiBackend")}
            </FormLabel>
            <Input
              id="grokbuild-api-backend"
              value={apiBackend}
              onChange={(event) => {
                const value = event.target.value;
                setApiBackend(value);
                markRawConfigBehindFields();
              }}
              placeholder="responses"
              autoComplete="off"
            />
          </FormItem>

          <FormItem>
            <FormLabel htmlFor="grokbuild-context-window">
              {t("grokBuild.contextWindow")}
            </FormLabel>
            <Input
              id="grokbuild-context-window"
              type="number"
              min={1}
              step={1}
              value={contextWindow}
              onChange={(event) => {
                const value = event.target.value;
                setContextWindow(value);
                markRawConfigBehindFields();
              }}
            />
          </FormItem>
        </div>

        <CodexFormFields
          appId="grokbuild"
          providerId={providerId}
          codexApiKey={apiKey}
          onApiKeyChange={handleApiKeyChange}
          category={category}
          shouldShowApiKeyLink={Boolean(websiteUrl)}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
          shouldShowSpeedTest
          codexBaseUrl={baseUrl}
          onBaseUrlChange={handleBaseUrlChange}
          isFullUrl={isFullUrl}
          onFullUrlChange={setIsFullUrl}
          isEndpointModalOpen={isEndpointModalOpen}
          onEndpointModalToggle={setIsEndpointModalOpen}
          onCustomEndpointsChange={setDraftCustomEndpoints}
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          codexModel={upstreamModel}
          onModelChange={handleUpstreamModelChange}
          apiFormat={apiFormat}
          onApiFormatChange={handleApiFormatChange}
          anthropicAuthField={anthropicAuthField}
          onAnthropicAuthFieldChange={setAnthropicAuthField}
          impersonateClaudeCode={impersonateClaudeCode}
          onImpersonateClaudeCodeChange={setImpersonateClaudeCode}
          maxOutputTokens={maxOutputTokens}
          onMaxOutputTokensChange={setMaxOutputTokens}
          codexChatReasoning={codexChatReasoning}
          onCodexChatReasoningChange={setCodexChatReasoning}
          promptCacheRouting={promptCacheRouting}
          onPromptCacheRoutingChange={setPromptCacheRouting}
          speedTestEndpoints={speedTestEndpoints}
          customUserAgent={customUserAgent}
          onCustomUserAgentChange={setCustomUserAgent}
          localProxyHeadersOverride={headersOverride}
          onLocalProxyHeadersOverrideChange={setHeadersOverride}
          localProxyBodyOverride={bodyOverride}
          onLocalProxyBodyOverrideChange={setBodyOverride}
        />

        <div className="space-y-2">
          <FormLabel htmlFor="grokbuild-config-toml">
            {t("grokBuild.rawConfig")}
          </FormLabel>
          <JsonEditor
            value={rawConfig}
            onChange={handleRawConfigChange}
            placeholder=""
            darkMode={isDarkMode}
            rows={12}
            showValidation={false}
            language="javascript"
          />
          {rawConfigError && (
            <p className="text-xs text-destructive">
              {t("grokBuild.invalidToml", {
                error: rawConfigError,
              })}
            </p>
          )}
        </div>

        <FormField
          control={form.control}
          name="settingsConfig"
          render={() => (
            <FormItem className="hidden">
              <FormControl>
                <Input type="hidden" />
              </FormControl>
              <FormMessage />
            </FormItem>
          )}
        />

        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button variant="outline" type="button" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={isSubmitting}>
              {submitLabel}
            </Button>
          </div>
        )}
      </form>
    </Form>
  );
}
