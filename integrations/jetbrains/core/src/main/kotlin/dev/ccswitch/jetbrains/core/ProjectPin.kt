package dev.ccswitch.jetbrains.core

/**
 * The `[provider]` table of a project's `.cc-switch.toml` (AG-01,
 * ADR-0017): provider names per app, safe to commit. `cc-switch-cli run`
 * uses it, and CC Switch applies it when the project is pinned there. The
 * file is edited line by line so other tables, comments and formatting are
 * kept.
 */
object ProjectPin {
    const val FILE = ".cc-switch.toml"

    private val header = Regex("""^\s*\[\s*([^\]\s]+)\s*]\s*(#.*)?$""")
    private val entry = Regex("""^\s*("?)([A-Za-z0-9_-]+)\1\s*=\s*"((?:[^"\\]|\\.)*)"\s*(#.*)?$""")

    private fun unescape(s: String) = s.replace("\\\"", "\"").replace("\\\\", "\\")

    private fun escape(s: String) = s.replace("\\", "\\\\").replace("\"", "\\\"")

    /** Line range of the `[provider]` table body (start inclusive, end exclusive). */
    private fun table(lines: List<String>): IntRange? {
        val start = lines.indexOfFirst { header.matchEntire(it)?.groupValues?.get(1) == "provider" }
        if (start < 0) return null
        var end = start + 1
        while (end < lines.size && header.matchEntire(lines[end]) == null && !lines[end].trimStart().startsWith("[")) end++
        return (start + 1) until end
    }

    /** App id → pinned provider name. */
    fun read(text: String): Map<String, String> {
        val lines = text.lines()
        val range = table(lines) ?: return emptyMap()
        val out = LinkedHashMap<String, String>()
        for (i in range) {
            val m = entry.matchEntire(lines[i]) ?: continue
            out[m.groupValues[2]] = unescape(m.groupValues[3])
        }
        return out
    }

    /** Pin (`provider` non-null) or unpin `app`; returns the new text. */
    fun set(text: String, app: String, provider: String?): String {
        require(Regex("[A-Za-z0-9_-]+").matches(app)) { "invalid app id" }
        val lines = text.lines().toMutableList()
        if (lines.size == 1 && lines[0].isEmpty()) lines.clear()
        val line = provider?.let { "$app = \"${escape(it)}\"" }
        val range = table(lines)
        if (range == null) {
            if (line == null) return text
            while (lines.isNotEmpty() && lines.last().isBlank()) lines.removeAt(lines.size - 1)
            if (lines.isNotEmpty()) lines.add("")
            lines.add("[provider]")
            lines.add(line)
            return lines.joinToString("\n") + "\n"
        }
        val existing = range.firstOrNull { entry.matchEntire(lines[it])?.groupValues?.get(2) == app }
        when {
            existing != null && line != null -> lines[existing] = line
            existing != null -> lines.removeAt(existing)
            line != null -> {
                // After the last entry of the table, before trailing blank lines.
                var at = range.last + 1
                while (at > range.first && lines[at - 1].isBlank()) at--
                lines.add(at, line)
            }
        }
        val out = lines.joinToString("\n")
        return if (out.endsWith("\n")) out else "$out\n"
    }
}
