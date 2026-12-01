package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.components.PersistentStateComponent
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage
import com.intellij.openapi.components.service
import dev.ccswitch.jetbrains.core.Snapshot

/** Application-level settings (Settings → Tools → CC Switch). */
@Service(Service.Level.APP)
@State(name = "CcSwitchSettings", storages = [Storage("cc-switch.xml")])
class CcSwitchSettings : PersistentStateComponent<CcSwitchSettings.Data> {
    data class Data(
        var apps: String = "claude, codex, gemini",
        var dataDir: String = "",
        var cliPath: String = "cc-switch-cli",
        var refreshSeconds: Int = 30,
        var showSpend: Boolean = true,
    )

    private var data = Data()

    override fun getState(): Data = data

    override fun loadState(state: Data) {
        data = state
    }

    val appIds: List<String> get() = Snapshot.appIds(data.apps)

    companion object {
        fun get(): CcSwitchSettings = service()
    }
}
