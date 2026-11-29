import type { VendorMeta } from "./types";

export const katCoder = {
  name: "KAT-Coder",
  websiteUrl: "https://console.streamlake.ai",
  baseUrl:
    "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/claude-code-proxy",
  apiKeyUrl: "https://console.streamlake.ai/console/api-key",
  category: "cn_official",
  icon: "catcoder",
} satisfies VendorMeta;
