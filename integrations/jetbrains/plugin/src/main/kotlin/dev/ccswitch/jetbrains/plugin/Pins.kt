package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.command.WriteCommandAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.project.guessProjectDir
import com.intellij.openapi.vfs.VfsUtil
import com.intellij.openapi.vfs.VirtualFile
import dev.ccswitch.jetbrains.core.ProjectPin
import java.nio.file.Files
import java.nio.file.Paths

/**
 * The project's `.cc-switch.toml` `[provider]` table (AG-01). Written through
 * the VFS in a command, so the edit is undoable and open editors update.
 */
object Pins {
    fun read(project: Project): Map<String, String> {
        val base = project.basePath ?: return emptyMap()
        val file = Paths.get(base, ProjectPin.FILE)
        return runCatching { ProjectPin.read(Files.readString(file)) }.getOrDefault(emptyMap())
    }

    /** Pins (`provider` non-null) or unpins `app` in `dir/.cc-switch.toml`. Call on the EDT. */
    fun update(project: Project, dir: VirtualFile, app: String, provider: String?) {
        WriteCommandAction.runWriteCommandAction(project, CcSwitchBundle.message("pin.command"), null, {
            val existing = dir.findChild(ProjectPin.FILE)
            val before = existing?.let { VfsUtil.loadText(it) } ?: ""
            val after = ProjectPin.set(before, app, provider)
            if (after != before) {
                val file = existing ?: dir.createChildData(this, ProjectPin.FILE)
                VfsUtil.saveText(file, after)
            }
        })
    }

    fun projectDir(project: Project): VirtualFile? = project.guessProjectDir()
}
