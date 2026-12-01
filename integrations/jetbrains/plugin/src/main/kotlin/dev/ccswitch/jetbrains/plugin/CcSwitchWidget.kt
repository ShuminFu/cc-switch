package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.wm.StatusBar
import com.intellij.openapi.wm.StatusBarWidget
import com.intellij.openapi.wm.StatusBarWidgetFactory
import com.intellij.util.Consumer
import dev.ccswitch.jetbrains.core.Format
import java.awt.Component
import java.awt.event.MouseEvent

class CcSwitchWidgetFactory : StatusBarWidgetFactory {
    override fun getId(): String = ID

    override fun getDisplayName(): String = CcSwitchBundle.message("widget.name")

    override fun createWidget(project: Project): StatusBarWidget = CcSwitchWidget(project)

    companion object {
        const val ID = "CcSwitch.Status"
    }
}

/** `Claude: DeepSeek · Codex: OpenAI · $1.23 today`; click to switch. */
class CcSwitchWidget(private val project: Project) : StatusBarWidget, StatusBarWidget.TextPresentation {
    private var statusBar: StatusBar? = null

    override fun ID(): String = CcSwitchWidgetFactory.ID

    override fun install(statusBar: StatusBar) {
        this.statusBar = statusBar
        ApplicationManager.getApplication().messageBus.connect(this).subscribe(
            SnapshotListener.TOPIC,
            SnapshotListener { ApplicationManager.getApplication().invokeLater { statusBar.updateWidget(ID()) } },
        )
        CcSwitchService.get().ensureScheduled()
    }

    override fun getPresentation(): StatusBarWidget.WidgetPresentation = this

    override fun getText(): String {
        val s = CcSwitchService.get().snapshot ?: return CcSwitchBundle.message("widget.loading")
        if (s.error != null) return CcSwitchBundle.message("widget.unavailable")
        return Format.statusText(s.lists, s.usage)
    }

    override fun getAlignment(): Float = Component.CENTER_ALIGNMENT

    override fun getTooltipText(): String {
        val s = CcSwitchService.get().snapshot ?: return CcSwitchBundle.message("widget.loading")
        if (s.error != null) return CcSwitchBundle.message("widget.error", s.error)
        return Format.tooltip(s.lists, s.usage, s.via, Pins.read(project))
    }

    override fun getClickConsumer(): Consumer<MouseEvent> = Consumer { e -> SwitchFlow.start(project, e.component) }

    override fun dispose() {
        statusBar = null
    }
}
