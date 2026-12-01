plugins {
    kotlin("jvm") version "2.2.21"
}

group = "dev.ccswitch.jetbrains"
version = "0.1.0"

repositories {
    mavenCentral()
}

dependencies {
    // The IDE ships the Kotlin standard library; the plugin must not bundle
    // another copy, so the core only compiles against it.
    compileOnly(kotlin("stdlib"))
    testImplementation(kotlin("test"))
    testImplementation("org.junit.jupiter:junit-jupiter:5.11.4")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

kotlin {
    jvmToolchain(21)
}

tasks.test {
    useJUnitPlatform()
}
