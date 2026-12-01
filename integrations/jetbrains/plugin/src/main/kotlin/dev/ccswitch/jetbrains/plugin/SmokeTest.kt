package dev.ccswitch.jetbrains.plugin

import com.intellij.ide.AppLifecycleListener
import com.intellij.openapi.actionSystem.ActionManager
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.options.Configurable
import com.intellij.openapi.wm.StatusBarWidgetFactory
import java.nio.file.Files
import java.nio.file.Paths

/**
 * `gradle smokeIde` (CI): with `-Dccswitch.smoke.out=<file>` the started IDE
 * checks the plugin's registrations, writes `ok` or the failures to the file
 * and exits. Without the property this listener does nothing.
 */
class SmokeTest : AppLifecycleListener {
    override fun appStarted() {
        val out = System.getProperty("ccswitch.smoke.out") ?: return
        val app = ApplicationManager.getApplication()
        app.executeOnPooledThread {
            val failures = checks()
            Files.createDirectories(Paths.get(out).parent)
            Files.writeString(Paths.get(out), if (failures.isEmpty()) "ok\n" else failures.joinToString("\n", postfix = "\n"))
            app.invokeLater { app.exit(true, true, false) }
        }
    }

    companion object {
        /** Registration checks shared with the platform test. */
        fun checks(): List<String> {
            val failures = mutableListOf<String>()
            if (StatusBarWidgetFactory.EP_NAME.extensionList.none { it.id == CcSwitchWidgetFactory.ID }) {
                failures.add("status bar widget not registered")
            }
            for (id in listOf("CcSwitch.SwitchProvider", "CcSwitch.PinProvider", "CcSwitch.Refresh")) {
                if (ActionManager.getInstance().getAction(id) == null) failures.add("action $id not registered")
            }
            if (Configurable.APPLICATION_CONFIGURABLE.extensionList.none { it.id == "dev.ccswitch.jetbrains.settings" }) {
                failures.add("settings page not registered")
            }
            runCatching { CcSwitchSettings.get().appIds }.onFailure { failures.add("settings service: ${it.message}") }
            // Reading the status must not throw even when CC Switch is absent.
            runCatching { CcSwitchService.get().refreshNow() }.onFailure { failures.add("refresh threw: ${it.message}") }
            return failures
        }
    }
}
