plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "io.github.chartizer"
    compileSdk = 35
    defaultConfig {
        applicationId = "io.github.chartizer"
        minSdk = 28
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        // JNA brings libraries for processors the core isn't built for.
        ndk { abiFilters += (System.getenv("ANDROID_ABIS") ?: "arm64-v8a").split(" ") }
    }
    buildTypes {
        release {
            // Only the code used (R8): 3.5 MB of it instead of 56. app/proguard-rules.pro keeps what is called by name.
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // The building machine's debug key: installs as it is; nothing is published.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    buildFeatures { compose = true }
}

dependencies {
    val bom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(bom)
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("net.java.dev.jna:jna:5.15.0@aar")
    // Unit tests of the plain-Kotlin parts (app/src/test; gradle testDebugUnitTest, run by build.sh).
    testImplementation("junit:junit:4.13.2")
}
