plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val betaAbi = providers.gradleProperty("fxckflowAbi").orElse("universal").get()
val packageAbis = when (betaAbi) {
    "universal" -> listOf("arm64-v8a", "x86_64")
    "arm64-v8a", "x86_64" -> listOf(betaAbi)
    else -> error("fxckflowAbi must be arm64-v8a, x86_64, or universal")
}

android {
    namespace = "com.fxckflow.app"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "com.fxckflow.app"
        minSdk = 33
        targetSdk = 35
        versionCode = 4
        versionName = "0.1.3"
        buildConfigField("boolean", "PRIVATE_BETA_TOOLS", "false")

        ndk {
            abiFilters += packageAbis
        }
    }

    buildTypes {
        create("beta") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            buildConfigField("boolean", "PRIVATE_BETA_TOOLS", "true")
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.10.01")
    implementation(composeBom)
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-service:2.8.7")
    implementation("androidx.savedstate:savedstate-ktx:1.2.1")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}
