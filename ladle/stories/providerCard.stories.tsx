import type { Story } from "@ladle/react";
import { action } from "@ladle/react";
import { ProviderCard } from "@/components/providers/ProviderCard";
import type { Provider } from "@/types";

export default { title: "Provider card" };

const provider = (id: string, name: string, url: string): Provider => ({
  id,
  name,
  websiteUrl: url,
  category: "third_party",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: `${url}/v1`,
      ANTHROPIC_AUTH_TOKEN: "sk-ladle-placeholder",
    },
  },
});

const handlers = {
  onSwitch: action("switch"),
  onEdit: action("edit"),
  onDelete: action("delete"),
  onConfigureUsage: action("configureUsage"),
  onOpenWebsite: action("openWebsite"),
  onDuplicate: action("duplicate"),
  onTest: action("test"),
};

export const States: Story<{
  isProxyRunning: boolean;
  isAutoFailoverEnabled: boolean;
}> = ({ isProxyRunning, isAutoFailoverEnabled }) => (
  <div className="max-w-3xl space-y-3">
    <ProviderCard
      provider={provider(
        "current",
        "Anthropic (current)",
        "https://api.example.com",
      )}
      isCurrent
      appId="claude"
      isProxyRunning={isProxyRunning}
      isAutoFailoverEnabled={isAutoFailoverEnabled}
      failoverPriority={1}
      isInFailoverQueue={isAutoFailoverEnabled}
      {...handlers}
    />
    <ProviderCard
      provider={provider(
        "other",
        "Relay provider",
        "https://relay.example.org",
      )}
      isCurrent={false}
      appId="claude"
      isProxyRunning={isProxyRunning}
      isAutoFailoverEnabled={isAutoFailoverEnabled}
      failoverPriority={2}
      isInFailoverQueue={isAutoFailoverEnabled}
      {...handlers}
    />
    <ProviderCard
      provider={provider("testing", "Being tested", "https://slow.example.net")}
      isCurrent={false}
      appId="claude"
      isProxyRunning={isProxyRunning}
      isTesting
      {...handlers}
    />
  </div>
);
States.args = { isProxyRunning: false, isAutoFailoverEnabled: false };
