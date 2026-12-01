package dev.ccswitch.jetbrains.core

import java.util.concurrent.TimeUnit

data class ProviderEntry(val id: String, val name: String, val category: String?, val current: Boolean)

data class ProviderList(val app: String, val current: String, val providers: List<ProviderEntry>) {
    val currentName: String?
        get() = providers.firstOrNull { it.current }?.name ?: providers.firstOrNull { it.id == current }?.name
}

data class SwitchResult(val app: String, val providerId: String, val providerName: String, val warnings: List<String>)

/** Today's usage (`usage.today`): cost is a decimal string in USD. */
data class UsageToday(val app: String?, val totalCost: Double, val totalRequests: Long)

/**
 * How the plugin talks to CC Switch: the local API (PL-02, protocol v1
 * methods only) or `cc-switch-cli --json`.
 */
interface Backend {
    val kind: String

    fun listProviders(app: String): ProviderList

    fun switchProvider(app: String, provider: String): SwitchResult

    fun usageToday(app: String?): UsageToday
}

internal object Parse {
    fun providerList(value: Any?): ProviderList {
        val v = (if (value is List<*>) value.firstOrNull() else value).obj()
            ?: throw ApiException("unexpected providers.list result", -32000)
        return ProviderList(
            app = v.str("app") ?: "",
            current = v.str("current") ?: "",
            providers = v.list("providers").mapNotNull { it.obj() }.map {
                ProviderEntry(
                    id = it.str("id") ?: "",
                    name = it.str("name") ?: it.str("id") ?: "",
                    category = it.str("category"),
                    current = it.bool("current") ?: false,
                )
            },
        )
    }

    fun switchResult(value: Any?): SwitchResult {
        val v = value.obj() ?: throw ApiException("unexpected providers.switch result", -32000)
        return SwitchResult(
            app = v.str("app") ?: "",
            providerId = v.str("providerId") ?: "",
            providerName = v.str("providerName") ?: "",
            warnings = v.list("warnings").filterIsInstance<String>(),
        )
    }

    fun usage(value: Any?): UsageToday {
        val v = value.obj() ?: throw ApiException("unexpected usage.today result", -32000)
        return UsageToday(
            app = v.str("app"),
            totalCost = v.num("totalCost") ?: 0.0,
            totalRequests = v.num("totalRequests")?.toLong() ?: 0,
        )
    }
}

class ApiBackend(private val client: RpcClient) : Backend {
    override val kind = "api"

    private fun call(method: String, params: Map<String, Any?>): Any? =
        client.withConnection { it.invoke(method, params) }

    override fun listProviders(app: String) = Parse.providerList(call("providers.list", mapOf("app" to app)))

    override fun switchProvider(app: String, provider: String) =
        Parse.switchResult(call("providers.switch", mapOf("app" to app, "provider" to provider)))

    override fun usageToday(app: String?) =
        Parse.usage(call("usage.today", if (app == null) emptyMap() else mapOf("app" to app)))
}

/** Runs a program and returns its stdout; throws with stderr on failure. */
fun interface Exec {
    fun run(command: List<String>): String
}

object ProcessExec : Exec {
    override fun run(command: List<String>): String {
        val process = ProcessBuilder(command).redirectErrorStream(false).start()
        val stdout = process.inputStream.bufferedReader().readText()
        val stderr = process.errorStream.bufferedReader().readText()
        if (!process.waitFor(15, TimeUnit.SECONDS)) {
            process.destroyForcibly()
            throw ApiException("${command.first()} timed out", -32603)
        }
        if (process.exitValue() != 0) {
            throw ApiException(stderr.trim().ifEmpty { "${command.first()} exited with ${process.exitValue()}" }, -32000)
        }
        return stdout
    }
}

class CliBackend(private val cliPath: String, private val exec: Exec = ProcessExec) : Backend {
    override val kind = "cli"

    private fun json(vararg args: String): Any? = Json.parse(exec.run(listOf(cliPath, "--json") + args))

    override fun listProviders(app: String) = Parse.providerList(json("list", app))

    /** `--yes`: the IDE popup is the confirmation. */
    override fun switchProvider(app: String, provider: String) =
        Parse.switchResult(json("--yes", "switch", app, provider))

    override fun usageToday(app: String?) =
        Parse.usage(if (app == null) json("usage", "today") else json("usage", "today", app))
}

/** API when the discovery file has a plain token, else the CLI. */
fun createBackend(
    dataDir: String?,
    cliPath: String,
    connector: Connector = DefaultConnector,
    exec: Exec = ProcessExec,
): Backend {
    val discovery = Discovery.read(dataDir)
    return if (discovery != null && !discovery.tokenInKeychain) {
        ApiBackend(RpcClient(discovery.endpoint, discovery.token, connector))
    } else {
        CliBackend(cliPath.ifBlank { "cc-switch-cli" }, exec)
    }
}
