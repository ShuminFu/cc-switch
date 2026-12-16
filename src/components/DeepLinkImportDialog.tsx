// Implementation lives in ./deeplink/ (deep-link v2 trust model, SESS-10).
// The exported component is the always-mounted inbox; it loads the review
// dialog lazily when the first link arrives (CCS-094).
export { DeepLinkImportHost as DeepLinkImportDialog } from "./deeplink/DeepLinkImportHost";
