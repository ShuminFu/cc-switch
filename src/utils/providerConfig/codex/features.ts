/**
 * Codex config.toml: feature flags (goal mode, remote compaction).
 */
import { normalizeTomlText } from "@/utils/textNormalization";
import { parse as parseToml } from "smol-toml";
import { getIn } from "@/utils/objectPath";
import {
  TOML_GOALS_FEATURE_PATTERN,
  TOML_GOALS_FEATURE_REPLACE_PATTERN,
  TOML_PROVIDER_NAME_PATTERN,
  TOML_PROVIDER_NAME_REPLACE_PATTERN,
  getCodexCustomProviderSectionName,
  getCodexModelProviderName,
  isCustomCodexModelProviderId,
} from "./shared";
import {
  finalizeTomlText,
  findTomlAssignmentInRange,
  findTomlLineInRange,
  getTomlSectionInsertIndex,
  getTomlSectionRange,
  getTopLevelEndIndex,
  hasTomlSectionBodyContent,
  tomlBasicString,
} from "../toml/lines";

export const isCodexGoalModeEnabled = (
  configText: string | undefined | null,
): boolean => {
  try {
    const raw = typeof configText === "string" ? configText : "";
    const text = normalizeTomlText(raw);
    if (!text) return false;

    try {
      const parsed = parseToml(text) as Record<string, unknown>;
      return getIn(parsed, "features", "goals") === true;
    } catch {
      // Fall back to line scanning while the user is editing invalid TOML.
    }

    const lines = text.split("\n");
    const featureRange = getTomlSectionRange(lines, "features");
    if (!featureRange) return false;

    const index = findTomlLineInRange(
      lines,
      TOML_GOALS_FEATURE_PATTERN,
      featureRange.bodyStartIndex,
      featureRange.bodyEndIndex,
    );
    if (index === -1) return false;

    return lines[index].match(TOML_GOALS_FEATURE_PATTERN)?.[1] === "true";
  } catch {
    return false;
  }
};

export const setCodexGoalMode = (
  configText: string,
  enabled: boolean,
): string => {
  const normalizedText = normalizeTomlText(configText);
  const lines = normalizedText ? normalizedText.split("\n") : [];
  let featureRange = getTomlSectionRange(lines, "features");

  if (featureRange) {
    const goalLineIndex = findTomlLineInRange(
      lines,
      TOML_GOALS_FEATURE_REPLACE_PATTERN,
      featureRange.bodyStartIndex,
      featureRange.bodyEndIndex,
    );

    if (enabled) {
      if (goalLineIndex !== -1) {
        lines[goalLineIndex] = lines[goalLineIndex].replace(
          TOML_GOALS_FEATURE_REPLACE_PATTERN,
          "$1true$3",
        );
      } else {
        lines.splice(
          getTomlSectionInsertIndex(lines, featureRange),
          0,
          "goals = true",
        );
      }
      return finalizeTomlText(lines);
    }

    if (goalLineIndex !== -1) {
      lines.splice(goalLineIndex, 1);
      featureRange = getTomlSectionRange(lines, "features");
      if (featureRange && !hasTomlSectionBodyContent(lines, featureRange)) {
        lines.splice(
          featureRange.headerLineIndex,
          featureRange.bodyEndIndex - featureRange.headerLineIndex,
        );
      }
    }
    return finalizeTomlText(lines);
  }

  if (!enabled) return normalizedText;

  const topLevelEndIndex = getTopLevelEndIndex(lines);
  const sectionLines: string[] = [];
  if (topLevelEndIndex > 0 && lines[topLevelEndIndex - 1].trim() !== "") {
    sectionLines.push("");
  }
  sectionLines.push("[features]", "goals = true");
  if (
    topLevelEndIndex < lines.length &&
    lines[topLevelEndIndex]?.trim() !== ""
  ) {
    sectionLines.push("");
  }

  lines.splice(topLevelEndIndex, 0, ...sectionLines);
  return finalizeTomlText(lines);
};

export const isCodexRemoteCompactionEnabled = (
  configText: string | undefined | null,
): boolean => {
  try {
    const raw = typeof configText === "string" ? configText : "";
    const text = normalizeTomlText(raw);
    if (!text) return false;

    try {
      const parsed = parseToml(text) as Record<string, unknown>;
      const providerId =
        typeof parsed.model_provider === "string"
          ? parsed.model_provider.trim()
          : "";
      if (!providerId || !isCustomCodexModelProviderId(providerId)) {
        return false;
      }

      return getIn(parsed, "model_providers", providerId, "name") === "OpenAI";
    } catch {
      // Fall back to line scanning while the user is editing invalid TOML.
    }

    const lines = text.split("\n");
    const targetSectionName = getCodexCustomProviderSectionName(text);
    if (!targetSectionName) return false;

    const sectionRange = getTomlSectionRange(lines, targetSectionName);
    if (!sectionRange) return false;

    const nameAssignment = findTomlAssignmentInRange(
      lines,
      TOML_PROVIDER_NAME_PATTERN,
      sectionRange.bodyStartIndex,
      sectionRange.bodyEndIndex,
      targetSectionName,
    );

    return nameAssignment?.value === "OpenAI";
  } catch {
    return false;
  }
};

export const setCodexRemoteCompaction = (
  configText: string,
  enabled: boolean,
  fallbackProviderName?: string,
): string => {
  const normalizedText = normalizeTomlText(configText);
  const lines = normalizedText ? normalizedText.split("\n") : [];
  const targetSectionName = getCodexCustomProviderSectionName(normalizedText);

  if (!targetSectionName) {
    return normalizedText;
  }

  let targetSectionRange = getTomlSectionRange(lines, targetSectionName);
  const replacementName = enabled
    ? "OpenAI"
    : fallbackProviderName?.trim() ||
      getCodexModelProviderName(normalizedText) ||
      "custom";
  const replacementLine = `name = ${tomlBasicString(replacementName)}`;

  if (targetSectionRange) {
    const nameLine = findTomlLineInRange(
      lines,
      TOML_PROVIDER_NAME_REPLACE_PATTERN,
      targetSectionRange.bodyStartIndex,
      targetSectionRange.bodyEndIndex,
    );

    if (nameLine !== -1) {
      lines[nameLine] = lines[nameLine].replace(
        TOML_PROVIDER_NAME_REPLACE_PATTERN,
        `$1${tomlBasicString(replacementName)}$2`,
      );
      return finalizeTomlText(lines);
    }

    lines.splice(
      getTomlSectionInsertIndex(lines, targetSectionRange),
      0,
      replacementLine,
    );
    return finalizeTomlText(lines);
  }

  if (!enabled) return normalizedText;

  if (lines.length > 0 && lines[lines.length - 1].trim() !== "") {
    lines.push("");
  }

  lines.push(`[${targetSectionName}]`, replacementLine);
  targetSectionRange = getTomlSectionRange(lines, targetSectionName);
  return targetSectionRange ? finalizeTomlText(lines) : normalizedText;
};
