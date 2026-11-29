import type { VendorMeta } from "./types";

export const geminiNative = {
  name: "Gemini Native",
  websiteUrl: "https://ai.google.dev/gemini-api",
  apiKeyUrl: "https://aistudio.google.com/app/apikey",
  category: "third_party",
  icon: "gemini",
  iconColor: "#4285F4",

  endpointCandidates: ["https://generativelanguage.googleapis.com"],
} satisfies VendorMeta;
