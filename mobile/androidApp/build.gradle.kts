import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.compose")
    id("org.jetbrains.kotlin.plugin.compose")
}

val brulionVersionName: String =
    (project.findProperty("brulionVersionName") as? String)?.trim()?.takeIf { it.isNotEmpty() }
        ?: "0.56.0"

val brulionVersionCode: Int =
    (project.findProperty("brulionVersionCode") as? String)?.trim()?.takeIf { it.isNotEmpty() }?.let { raw ->
        raw.toIntOrNull()?.takeIf { it > 0 }
            ?: throw GradleException("Invalid -PbrulionVersionCode='$raw' (must be a positive integer).")
    } ?: 5600

val brulionApplicationId: String =
    (project.findProperty("brulionApplicationId") as? String)?.trim()?.takeIf { it.isNotEmpty() }
        ?: "io.github.januszbit.brulion.mobile"

val brulionAbiFilters: List<String> =
    (project.findProperty("brulionAbiFilters") as? String)
        ?.split(',')
        ?.map { it.trim() }
        ?.filter { it.isNotEmpty() }
        ?.takeIf { it.isNotEmpty() }
        ?: listOf("arm64-v8a")

val releaseKeystorePath: String? = System.getenv("BRULION_ANDROID_KEYSTORE")?.trim()?.takeIf { it.isNotEmpty() }
val releaseKeystorePass: String? = System.getenv("BRULION_ANDROID_KEYSTORE_PASS")?.takeIf { it.isNotEmpty() }
val releaseKeyAlias: String? = System.getenv("BRULION_ANDROID_KEY_ALIAS")?.trim()?.takeIf { it.isNotEmpty() }
val releaseKeyPass: String? = System.getenv("BRULION_ANDROID_KEY_PASS")?.takeIf { it.isNotEmpty() }
    ?: releaseKeystorePass

val hasReleaseSigning: Boolean =
    releaseKeystorePath != null &&
        releaseKeystorePass != null &&
        releaseKeyAlias != null &&
        releaseKeyPass != null

if (releaseKeystorePath != null && !hasReleaseSigning) {
    throw GradleException(
        "BRULION_ANDROID_KEYSTORE is set, but BRULION_ANDROID_KEYSTORE_PASS and " +
            "BRULION_ANDROID_KEY_ALIAS must also be provided for release signing.",
    )
}

android {
    namespace = "io.github.januszbit.brulion.mobile.app"
    compileSdk = 35

    defaultConfig {
        applicationId = brulionApplicationId
        minSdk = 26
        targetSdk = 35
        versionCode = brulionVersionCode
        versionName = brulionVersionName
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"

        ndk {
            abiFilters += brulionAbiFilters
        }
    }

    // Omit Google's encrypted DependencyInfoBlock for reproducible F-Droid builds.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    packaging {
        jniLibs {
            // Keep native .so libraries uncompressed and 16 KB page-aligned (Android 15+).
            useLegacyPackaging = false
        }
    }

    if (hasReleaseSigning) {
        val keystoreFile = File(releaseKeystorePath!!)
        if (!keystoreFile.isFile) {
            throw GradleException("BRULION_ANDROID_KEYSTORE file does not exist: ${keystoreFile.absolutePath}")
        }
        signingConfigs {
            create("release") {
                storeFile = keystoreFile
                storePassword = releaseKeystorePass
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPass
            }
        }
    }

    buildTypes {
        getByName("release") {
            isMinifyEnabled = false
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }

    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
    }
}

dependencies {
    implementation(project(":shared"))
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.core:core-ktx:1.13.1")
    implementation(compose.material3)
    implementation(compose.ui)
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
    androidTestImplementation("androidx.compose.ui:ui-test-junit4:1.7.3")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    debugImplementation("androidx.compose.ui:ui-test-manifest:1.7.3")
}
