package dev.ccswitch.jetbrains.core

import java.util.Locale

/** Status bar and popup texts (no IntelliJ dependency, unit tested). */
object Format {
    private val APP_LABELS = mapOf(
        "claude" to "Claude",
        "claude-desktop" to "Claude Desktop",
        "codex" to "Codex",
        "gemini" to "Gemini",
        "grokbuild" to "Grok Build",
        "opencode" to "OpenCode",
        "openclaw" to "OpenClaw",
        "hermes" to "Hermes",
    )

    fun appLabel(app: String): String = APP_LABELS[app] ?: app

    fun cost(usd: Double): String = String.format(Locale.ROOT, "$%.2f", usd)

    /** `Claude: DeepSeek · Codex: OpenAI · $1.23 today`, shortened to `maxLength`. */
    fun statusText(lists: List<ProviderList>, usage: UsageToday?, maxLength: Int = 60): String {
        val parts = lists.mapNotNull { l -> l.currentName?.let { "${appLabel(l.app)}: $it" } }.toMutableList()
        if (usage != null) parts.add("${cost(usage.totalCost)} today")
        if (parts.isEmpty()) return "CC Switch"
        val text = parts.joinToString(" · ")
        return if (text.length > maxLength) text.take(maxLength - 1) + "…" else text
    }

    fun tooltip(lists: List<ProviderList>, usage: UsageToday?, via: String, pins: Map<String, String>): String {
        val lines = lists.map { l ->
            val pin = pins[l.app]?.let { " · pinned here: $it" } ?: ""
            "${appLabel(l.app)}: ${l.currentName ?: "–"} (${l.providers.size})$pin"
        }.toMutableList()
        if (usage != null) lines.add("Today: ${cost(usage.totalCost)} · ${usage.totalRequests} requests")
        lines.add(if (via == "api") "Connected to CC Switch" else "Using cc-switch-cli")
        lines.add("Click to switch provider")
        return lines.joinToString("\n")
    }

    /** Popup row for a provider: `✓ Name` for the current one. */
    fun providerLabel(p: ProviderEntry): String = if (p.current) "✓ ${p.name}" else p.name
}
