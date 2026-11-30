/**
 * First-run wizard progress (CCS-730), kept locally so "Finish later"
 * resumes at the same step on the next start.
 */
export const ONBOARDING_STEPS = [
  "welcome",
  "detect",
  "import",
  "preset",
  "proxy",
  "test",
  "done",
] as const;

export type OnboardingStep = (typeof ONBOARDING_STEPS)[number];

export interface OnboardingProgress {
  step: OnboardingStep;
  /** Provider added in the preset step (Claude Code), tested in "test". */
  addedProviderId?: string;
  addedProviderName?: string;
}

export const ONBOARDING_STORAGE_KEY = "cc-switch-onboarding";

export function loadOnboardingProgress(): OnboardingProgress {
  try {
    const raw = window.localStorage.getItem(ONBOARDING_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<OnboardingProgress>;
      if (ONBOARDING_STEPS.includes(parsed.step as OnboardingStep)) {
        return {
          step: parsed.step as OnboardingStep,
          addedProviderId:
            typeof parsed.addedProviderId === "string"
              ? parsed.addedProviderId
              : undefined,
          addedProviderName:
            typeof parsed.addedProviderName === "string"
              ? parsed.addedProviderName
              : undefined,
        };
      }
    }
  } catch {
    // Unreadable progress starts over.
  }
  return { step: "welcome" };
}

export function saveOnboardingProgress(progress: OnboardingProgress | null) {
  try {
    if (progress) {
      window.localStorage.setItem(
        ONBOARDING_STORAGE_KEY,
        JSON.stringify(progress),
      );
    } else {
      window.localStorage.removeItem(ONBOARDING_STORAGE_KEY);
    }
  } catch {
    // Storage unavailable: progress is session-only.
  }
}
