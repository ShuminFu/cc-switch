package dev.ccswitch.jetbrains.core

/** What the status bar shows: one provider list per configured app and today's spend. */
data class Snapshot(
    val lists: List<ProviderList>,
    val usage: UsageToday?,
    /** `api` or `cli`. */
    val via: String,
    /** First error when no app could be read. */
    val error: String?,
) {
    companion object {
        /** Parses the `apps` setting (`claude, codex`) into app ids, keeping order. */
        fun appIds(setting: String): List<String> =
            setting.split(',', ' ', '\n').map { it.trim() }.filter { it.matches(Regex("[A-Za-z0-9_-]+")) }.distinct()

        /**
         * Reads every app; one failing app (e.g. not installed) does not hide
         * the others. Spend is optional and its failure is not an error.
         */
        fun load(backend: Backend, apps: List<String>, withUsage: Boolean): Snapshot {
            var error: String? = null
            val lists = apps.mapNotNull { app ->
                runCatching { backend.listProviders(app) }
                    .onFailure { if (error == null) error = it.message ?: it.javaClass.simpleName }
                    .getOrNull()
            }
            val usage = if (withUsage) runCatching { backend.usageToday(null) }.getOrNull() else null
            return Snapshot(lists, usage, backend.kind, if (lists.isEmpty()) error else null)
        }
    }
}
