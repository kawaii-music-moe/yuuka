plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

/*
 * Wear OS（Pixel Watch 3 など）用のクライアント。サーバーには直接つながず、スマホのアプリ（:app）と
 * Wearable Data Layer でやり取りする（ログイン・エージェントの選択・API 呼び出しはすべてスマホ側）。
 *
 * Data Layer は「同じ applicationId・同じ署名鍵」のアプリ同士でしか届かない。applicationId は :app と同じにし、
 * 署名も :app と同じ環境変数（ANDROID_KEYSTORE_FILE 等）で行う。debug ビルド同士は同じ端末の debug 鍵なので届く。
 */

val appVersionCode: Int = (gradle.startParameter.projectProperties["versionCode"] ?: System.getenv("ANDROID_VERSION_CODE"))?.toIntOrNull() ?: 1

val releaseKeystore: File? = System.getenv("ANDROID_KEYSTORE_FILE")?.takeIf { it.isNotBlank() }?.let(::file)?.takeIf { it.isFile }

android {
    namespace = "moe.kawaiimusic.agentdesk.watch"
    compileSdk = 35

    defaultConfig {
        // スマホのアプリと同じ（Data Layer の宛先になる条件）。
        applicationId = "moe.kawaiimusic.agentdesk"
        // Wear OS 3 以降（Pixel Watch 3 は Wear OS 5 = API 34）。
        minSdk = 30
        targetSdk = 35
        versionCode = appVersionCode
        versionName = "3.0.0"
    }

    // スマホとのメッセージの形と JSON の変換。スマホのアプリ（:app）と同じソースを使う。
    sourceSets.getByName("main") {
        java.srcDir(rootProject.file("wear-protocol/src/main/java"))
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = releaseKeystore
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD") ?: System.getenv("ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }

    packaging {
        resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)

    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.compose.material.icons.extended)
    debugImplementation(libs.compose.ui.tooling)
    implementation(libs.wear.compose.material)
    implementation(libs.wear.compose.foundation)
    implementation(libs.wear.compose.navigation)

    implementation(libs.play.services.wearable)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.coroutines.play.services)
    implementation(libs.kotlinx.serialization.json)

    testImplementation(libs.junit)
}
