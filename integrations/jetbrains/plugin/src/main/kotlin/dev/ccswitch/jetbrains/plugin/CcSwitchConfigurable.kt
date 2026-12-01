package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.options.BoundConfigurable
import com.intellij.openapi.ui.DialogPanel
import com.intellij.ui.dsl.builder.AlignX
import com.intellij.ui.dsl.builder.bindIntText
import com.intellij.ui.dsl.builder.bindSelected
import com.intellij.ui.dsl.builder.bindText
import com.intellij.ui.dsl.builder.panel

class CcSwitchConfigurable : BoundConfigurable(CcSwitchBundle.message("widget.name")) {
    override fun createPanel(): DialogPanel {
        val s = CcSwitchSettings.get().state
        return panel {
            row(CcSwitchBundle.message("settings.apps")) {
                textField().bindText(s::apps).align(AlignX.FILL).comment(CcSwitchBundle.message("settings.apps.comment"))
            }
            row(CcSwitchBundle.message("settings.dataDir")) {
                textField().bindText(s::dataDir).align(AlignX.FILL).comment(CcSwitchBundle.message("settings.dataDir.comment"))
            }
            row(CcSwitchBundle.message("settings.cliPath")) {
                textField().bindText(s::cliPath).align(AlignX.FILL)
            }
            row(CcSwitchBundle.message("settings.refresh")) {
                intTextField(5..3600).bindIntText(s::refreshSeconds)
            }
            row {
                checkBox(CcSwitchBundle.message("settings.showSpend")).bindSelected(s::showSpend)
            }
        }
    }

    override fun apply() {
        super.apply()
        CcSwitchService.get().schedule()
    }
}
