package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.notification.NotificationType
import dev.ccswitch.jetbrains.core.Format
import dev.ccswitch.jetbrains.core.ProviderEntry

class SwitchProviderAction : AnAction() {
    override fun actionPerformed(e: AnActionEvent) {
        SwitchFlow.start(e.project ?: return, null)
    }

    override fun update(e: AnActionEvent) {
        e.presentation.isEnabled = e.project != null
    }

    override fun getActionUpdateThread() = ActionUpdateThread.BGT
}

class RefreshAction : AnAction() {
    override fun actionPerformed(e: AnActionEvent) {
        CcSwitchService.get().refreshAsync()
    }

    override fun getActionUpdateThread() = ActionUpdateThread.BGT
}

/**
 * Pins a provider for this project in `.cc-switch.toml` (AG-01) without
 * switching the global one; "Unpin" removes the app's entry.
 */
class PinProviderAction : AnAction() {
    override fun actionPerformed(e: AnActionEvent) {
        val project = e.project ?: return
        val dir = Pins.projectDir(project)
        if (dir == null) {
            SwitchFlow.notify(project, CcSwitchBundle.message("error.noProjectDir"), NotificationType.WARNING)
            return
        }
        SwitchFlow.chooseApp(project, null) { app ->
            SwitchFlow.loadProviders(project, app) { list ->
                val pinned = Pins.read(project)[app]
                val unpin = ProviderEntry(UNPIN, CcSwitchBundle.message("pin.unpin"), null, false)
                val rows = list.providers.map { it.copy(current = it.name == pinned) } + listOfNotNull(unpin.takeIf { pinned != null })
                SwitchFlow.chooseProvider(project, null, list.copy(providers = rows), CcSwitchBundle.message("popup.pin", Format.appLabel(app))) { p ->
                    val provider = if (p.id == UNPIN) null else p.name
                    Pins.update(project, dir, app, provider)
                    CcSwitchService.get().refreshAsync()
                }
            }
        }
    }

    override fun update(e: AnActionEvent) {
        e.presentation.isEnabled = e.project != null
    }

    override fun getActionUpdateThread() = ActionUpdateThread.BGT

    private companion object {
        const val UNPIN = "\u0000unpin"
    }
}
