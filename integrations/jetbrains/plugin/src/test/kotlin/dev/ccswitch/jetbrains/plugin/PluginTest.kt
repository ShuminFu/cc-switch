package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.vfs.VfsUtil
import com.intellij.testFramework.fixtures.BasePlatformTestCase
import dev.ccswitch.jetbrains.core.ProjectPin

/** Runs inside a headless IDE with plugin.xml loaded. */
class PluginTest : BasePlatformTestCase() {
    fun testRegistrations() {
        assertEquals(emptyList<String>(), SmokeTest.checks().filterNot { it.startsWith("refresh threw") })
    }

    fun testPinWritesAndUndoesThroughTheVfs() {
        val dir = myFixture.tempDirFixture.findOrCreateDir("pin")
        val existing = myFixture.tempDirFixture.createFile("pin/${ProjectPin.FILE}", "# team\n[profile]\nname = \"w\"\n")
        Pins.update(project, dir, "claude", "Kimi")
        assertEquals("# team\n[profile]\nname = \"w\"\n\n[provider]\nclaude = \"Kimi\"\n", VfsUtil.loadText(existing))
        Pins.update(project, dir, "claude", null)
        assertEquals(emptyMap<String, String>(), ProjectPin.read(VfsUtil.loadText(existing)))
    }

    fun testPinCreatesTheFile() {
        val dir = myFixture.tempDirFixture.findOrCreateDir("fresh")
        Pins.update(project, dir, "codex", "OpenAI")
        val file = dir.findChild(ProjectPin.FILE)
        assertNotNull(file)
        assertEquals(mapOf("codex" to "OpenAI"), ProjectPin.read(VfsUtil.loadText(file!!)))
    }

    fun testSettingsDefaults() {
        assertEquals(listOf("claude", "codex", "gemini"), CcSwitchSettings().appIds)
    }
}
