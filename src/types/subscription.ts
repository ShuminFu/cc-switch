// CA-09: the shapes come from the generated Rust types.
import type { QuotaTier as GeneratedQuotaTier } from "@/types/generated/QuotaTier";
export type { CredentialStatus } from "@/types/generated/CredentialStatus";
export type { ExtraUsage } from "@/types/generated/ExtraUsage";
export type { SubscriptionQuota } from "@/types/generated/SubscriptionQuota";

/** A quota window; `planLabel` is frontend-only (parsed from a usage script's `extra`). */
export type QuotaTier = GeneratedQuotaTier & { planLabel?: string | null };
