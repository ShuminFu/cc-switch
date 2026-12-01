import org.jetbrains.intellij.platform.gradle.IntelliJPlatformType
import org.jetbrains.intellij.platform.gradle.TestFrameworkType
import org.jetbrains.kotlin.gradle.dsl.KotlinVersion

plugins {
    kotlin("jvm") version "2.2.21"
    id("org.jetbrains.intellij.platform") version "2.10.4"
}

group = "dev.ccswitch.jetbrains"
version = providers.gradleProperty("pluginVersion").get()

repositories {
    mavenCentral()
    intellijPlatform {
        defaultRepositories()
    }
}

dependencies {
    intellijPlatform {
        intellijIdeaCommunity(providers.gradleProperty("platformVersion"))
        testFramework(TestFrameworkType.Platform)
    }
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.opentest4j:opentest4j:1.3.0")
}

kotlin {
    jvmToolchain(21)
    compilerOptions {
        // The IDE ships the Kotlin stdlib; do not use newer stdlib APIs than
        // the oldest supported platform bundles.
        apiVersion.set(KotlinVersion.KOTLIN_2_1)
        languageVersion.set(KotlinVersion.KOTLIN_2_1)
    }
}

// The IDE-independent core (local API client, CLI fallback, pin file,
// texts) is compiled into the plugin; its unit tests live in ../core.
sourceSets {
    main {
        kotlin.srcDir("../core/src/main/kotlin")
    }
}

intellijPlatform {
    pluginConfiguration {
        version = providers.gradleProperty("pluginVersion")
        ideaVersion {
            sinceBuild = providers.gradleProperty("pluginSinceBuild")
            untilBuild = provider { null }
        }
    }
    pluginVerification {
        ides {
            providers.gradleProperty("verifierIdeVersions").get().split(',').map { it.trim() }.filter { it.isNotEmpty() }
                .forEach { create(IntelliJPlatformType.IntellijIdeaCommunity, it) }
        }
    }
    // Owner secrets (JetBrains Marketplace): see README "Publishing".
    signing {
        certificateChain = providers.environmentVariable("JETBRAINS_CERTIFICATE_CHAIN")
        privateKey = providers.environmentVariable("JETBRAINS_PRIVATE_KEY")
        password = providers.environmentVariable("JETBRAINS_PRIVATE_KEY_PASSWORD")
    }
    publishing {
        token = providers.environmentVariable("JETBRAINS_MARKETPLACE_TOKEN")
    }
}

// `gradle smokeIde`: starts a real IDE with the plugin, which checks that its
// status bar widget, actions and settings are registered, writes the result
// to `ccswitch.smoke.out` and exits (see SmokeTest.kt). CI runs it under Xvfb.
val smokeOut = layout.buildDirectory.file("smoke/result.txt")
intellijPlatformTesting {
    runIde {
        register("smokeIde") {
            task {
                val out = smokeOut
                jvmArgumentProviders += CommandLineArgumentProvider {
                    listOf(
                        "-Dccswitch.smoke.out=${out.get().asFile.absolutePath}",
                        "-Didea.trust.all.projects=true",
                        "-Djb.consents.confirmation.enabled=false",
                        "-Djb.privacy.policy.text=<!--999.999-->",
                        "-Dide.show.tips.on.startup.default.value=false",
                    )
                }
            }
        }
    }
}
