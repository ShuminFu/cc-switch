package dev.ccswitch.jetbrains.core

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.Paths

/**
 * The running app's discovery file (PL-02): `local-api.json` in the CC Switch
 * data folder names the socket / named pipe and the per-install API token.
 * When the app keeps the token in the OS keychain the file only holds a
 * `ccs-secret:v1:` reference, which the plugin does not resolve; it then uses
 * `cc-switch-cli`, which reads the keychain itself.
 */
data class Discovery(
    val version: Int,
    val endpoint: String,
    val token: String,
    val pid: Long,
    val dataDir: String,
    val appVersion: String,
) {
    val tokenInKeychain: Boolean get() = token.startsWith(KEYCHAIN_REF_PREFIX)

    /** Never print the token. */
    override fun toString(): String = "Discovery(version=$version, endpoint=$endpoint, appVersion=$appVersion)"

    companion object {
        const val FILE = "local-api.json"
        const val KEYCHAIN_REF_PREFIX = "ccs-secret:v1:"

        fun defaultDataDir(): Path = Paths.get(System.getProperty("user.home"), ".cc-switch")

        fun path(dataDir: String?): Path =
            (dataDir?.trim()?.takeIf { it.isNotEmpty() }?.let { Paths.get(it) } ?: defaultDataDir()).resolve(FILE)

        /** `null` when the text is not a discovery document. */
        fun parse(text: String): Discovery? {
            val d = runCatching { Json.parse(text) }.getOrNull().obj() ?: return null
            val endpoint = d.str("endpoint") ?: return null
            val token = d.str("token") ?: return null
            val version = d.num("version") ?: return null
            return Discovery(
                version = version.toInt(),
                endpoint = endpoint,
                token = token,
                pid = d.num("pid")?.toLong() ?: 0,
                dataDir = d.str("dataDir") ?: "",
                appVersion = d.str("appVersion") ?: "",
            )
        }

        fun read(dataDir: String?): Discovery? =
            runCatching { Files.readString(path(dataDir)) }.getOrNull()?.let(::parse)
    }
}
