import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("org.jetbrains.kotlin.multiplatform")
    id("com.android.library")
    id("org.jetbrains.compose")
    id("org.jetbrains.kotlin.plugin.compose")
}

kotlin {
    androidTarget {
        compilerOptions {
            jvmTarget.set(JvmTarget.JVM_21)
        }
    }

    jvm("desktop") {
        compilerOptions {
            jvmTarget.set(JvmTarget.JVM_21)
        }
    }

    sourceSets {
        val commonMain by getting {
            dependencies {
                implementation(compose.runtime)
                implementation(compose.foundation)
                implementation(compose.material3)
                implementation(compose.materialIconsExtended)
                implementation(compose.ui)
            }
        }

        val commonTest by getting {
            dependencies {
                implementation(kotlin("test"))
            }
        }

        val androidMain by getting {
            kotlin.srcDir("src/sharedJvm/kotlin")
            dependencies {
                implementation("androidx.core:core-ktx:1.13.1")
            }
        }

        val desktopMain by getting {
            kotlin.srcDir("src/sharedJvm/kotlin")
            dependencies {
                implementation(compose.desktop.currentOs)
                implementation("org.json:json:20240303")
            }
        }

        val desktopTest by getting {
            dependencies {
                implementation(kotlin("test"))
                implementation(compose.desktop.currentOs)
                @OptIn(org.jetbrains.compose.ExperimentalComposeLibrary::class)
                implementation(compose.uiTest)
                implementation("org.json:json:20240303")
            }
        }
    }
}

android {
    namespace = "io.github.januszbit.brulion.mobile.shared"
    compileSdk = 35

    defaultConfig {
        minSdk = 26
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }
}

tasks.withType<Test>().configureEach {
    val jniBuildDir = rootProject.file("jni/build").absolutePath
    val shotsDir = rootProject.file("build/screenshots").absolutePath
    val fontsDir = rootProject.file("../assets/fonts/ui").absolutePath
    systemProperty("java.library.path", jniBuildDir)
    systemProperty("brulion.jni.dir", jniBuildDir)
    systemProperty("brulion.screenshots.dir", shotsDir)
    systemProperty("brulion.fonts.dir", fontsDir)
    systemProperty("brulion.repo.root", rootProject.projectDir.parentFile.absolutePath)
    val existingLdPath = System.getenv("LD_LIBRARY_PATH").orEmpty()
    val mergedLdPath = if (existingLdPath.isBlank()) jniBuildDir else "$jniBuildDir:$existingLdPath"
    environment("LD_LIBRARY_PATH", mergedLdPath)
    testLogging {
        events("passed", "skipped", "failed", "standardOut", "standardError")
        showStandardStreams = true
    }
}
