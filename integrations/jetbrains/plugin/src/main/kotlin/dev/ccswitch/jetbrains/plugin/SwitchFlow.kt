package dev.ccswitch.jetbrains.plugin

import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.popup.JBPopup
import com.intellij.openapi.ui.popup.JBPopupFactory
import dev.ccswitch.jetbrains.core.Format
import dev.ccswitch.jetbrains.core.ProviderEntry
import dev.ccswitch.jetbrains.core.ProviderList
import java.awt.Component

/** App → provider popups shared by the widget and the actions. Backend calls run off the EDT. */
object SwitchFlow {
    private const val GROUP = "CC Switch"

    fun notify(project: Project?, text: String, type: NotificationType) {
        NotificationGroupManager.getInstance().getNotificationGroup(GROUP).createNotification(text, type).notify(project)
    }

    private fun show(popup: JBPopup, project: Project, anchor: Component?) {
        if (anchor != null && anchor.isShowing) popup.showUnderneathOf(anchor) else popup.showCenteredInCurrentWindow(project)
    }

    /** Asks for an app (skipped when only one is configured), then calls `then` on the EDT. */
    fun chooseApp(project: Project, anchor: Component?, then: (String) -> Unit) {
        val apps = CcSwitchSettings.get().appIds
        when (apps.size) {
            0 -> notify(project, CcSwitchBundle.message("error.noApps"), NotificationType.WARNING)
            1 -> then(apps[0])
            else -> show(
                JBPopupFactory.getInstance().createPopupChooserBuilder(apps)
                    .setTitle(CcSwitchBundle.message("popup.chooseApp"))
                    .setRenderer(com.intellij.ui.SimpleListCellRenderer.create("") { Format.appLabel(it) })
                    .setItemChosenCallback(then)
                    .createPopup(),
                project,
                anchor,
            )
        }
    }

    /** Loads the provider list in the background, then runs `then` on the EDT. */
    fun loadProviders(project: Project, app: String, then: (ProviderList) -> Unit) {
        ApplicationManager.getApplication().executeOnPooledThread {
            val result = runCatching { CcSwitchService.get().backend().listProviders(app) }
            ApplicationManager.getApplication().invokeLater {
                result.fold(then) { notify(project, CcSwitchBundle.message("error.load", it.message ?: ""), NotificationType.ERROR) }
            }
        }
    }

    fun chooseProvider(project: Project, anchor: Component?, list: ProviderList, title: String, then: (ProviderEntry) -> Unit) {
        if (list.providers.isEmpty()) {
            notify(project, CcSwitchBundle.message("error.noProviders", Format.appLabel(list.app)), NotificationType.INFORMATION)
            return
        }
        show(
            JBPopupFactory.getInstance().createPopupChooserBuilder(list.providers)
                .setTitle(title)
                .setRenderer(com.intellij.ui.SimpleListCellRenderer.create("") { Format.providerLabel(it) })
                .setNamerForFiltering { it.name }
                .setItemChosenCallback(then)
                .createPopup(),
            project,
            anchor,
        )
    }

    /** Widget click and Tools → CC Switch → Switch Provider. */
    fun start(project: Project, anchor: Component?) {
        chooseApp(project, anchor) { app ->
            loadProviders(project, app) { list ->
                chooseProvider(project, anchor, list, CcSwitchBundle.message("popup.switch", Format.appLabel(app))) { p ->
                    if (!p.current) switch(project, app, p)
                }
            }
        }
    }

    private fun switch(project: Project, app: String, p: ProviderEntry) {
        ApplicationManager.getApplication().executeOnPooledThread {
            val result = runCatching { CcSwitchService.get().backend().switchProvider(app, p.id) }
            result.onSuccess { CcSwitchService.get().refreshAsync() }
            ApplicationManager.getApplication().invokeLater {
                result.fold({ r ->
                    val text = CcSwitchBundle.message("switched", Format.appLabel(r.app), r.providerName)
                    notify(project, (listOf(text) + r.warnings).joinToString("\n"), NotificationType.INFORMATION)
                }) { notify(project, CcSwitchBundle.message("error.switch", it.message ?: ""), NotificationType.ERROR) }
            }
        }
    }
}
