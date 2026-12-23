plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

/**
 * 接続先 backend のオリジン（`https://host[:port]`）。デスクトップクライアントの `YUUKA_API_BASE` と同じく
 * ビルド時に焼き込む（アプリでは変更できない・ログイン画面で入力させない）。優先順: `-PyuukaApiBase=` → 環境変数 `YUUKA_API_BASE`。
 */
val explicitApiBase: String? = (
    gradle.startParameter.projectProperties["yuukaApiBase"]?.takeIf { it.isNotBlank() }
        ?: System.getenv("YUUKA_API_BASE")?.takeIf { it.isNotBlank() }
    )?.trimEnd('/')

// debug は未指定ならエミュレータからホストの backend（gradle.properties）。release に既定値は無い（checkReleaseApiBase が止める）。
val debugApiBase: String = explicitApiBase ?: providers.gradleProperty("yuukaApiBase").get().trimEnd('/')
val releaseApiBase: String = explicitApiBase.orEmpty()

/** 配布用 APK の versionCode（端末上で上書き更新できるよう、デプロイごとに増やして渡す。deploy-develop.sh はコミット数）。 */
val appVersionCode: Int = (gradle.startParameter.projectProperties["versionCode"] ?: System.getenv("ANDROID_VERSION_CODE"))?.toIntOrNull() ?: 1

/**
 * release 署名。`ANDROID_KEYSTORE_FILE` 等が揃っていればそれで署名する。無ければ debug 鍵で署名する
 * （インストールはできるが、ビルド環境ごとに鍵が変わると上書き更新できない。配布するなら固定の鍵を渡すこと）。
 */
val releaseKeystore: File? = System.getenv("ANDROID_KEYSTORE_FILE")?.takeIf { it.isNotBlank() }?.let(::file)?.takeIf { it.isFile }

android {
    namespace = "moe.kawaiimusic.agentdesk"
    compileSdk = 35

    defaultConfig {
        applicationId = "moe.kawaiimusic.agentdesk"
        minSdk = 26
        targetSdk = 35
        versionCode = appVersionCode
        versionName = "2.0.0"
    }

    // 時計とのメッセージの形と JSON の変換。時計のアプリ（:wear）と同じソースを使う。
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
        debug {
            // ローカル backend（http://10.0.2.2:7854 等）へ平文で繋げるのは debug ビルドだけ。
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            buildConfigField("String", "API_BASE", "\"$debugApiBase\"")
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            manifestPlaceholders["usesCleartextTraffic"] = "false"
            buildConfigField("String", "API_BASE", "\"$releaseApiBase\"")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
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

/** 接続先を指定し忘れた release ビルドを、どこにも繋がらない APK を作る前に止める。 */
val checkReleaseApiBase by tasks.registering {
    val specified = explicitApiBase != null
    doLast {
        if (!specified) {
            throw GradleException("release ビルドには接続先が必要です。-PyuukaApiBase=https://... か環境変数 YUUKA_API_BASE で指定してください。")
        }
    }
}
tasks.matching { it.name == "preReleaseBuild" }.configureEach { dependsOn(checkReleaseApiBase) }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.browser)

    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons.extended)
    debugImplementation(libs.compose.ui.tooling)

    implementation(libs.okhttp)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.coil.compose)
    implementation(libs.markdown.m3)
    implementation(libs.markdown.code)
    // サーバーから端末を起こす FCM（Google Play 開発者サービス）。設定値はサーバーから受け取るので google-services プラグインは使わない。
    implementation(libs.firebase.messaging)
    // 時計（clients/android/wear）との連携。時計からの音声の指示を中継し、アラームの鳴動を時計へ知らせる。
    implementation(libs.play.services.wearable)
    implementation(libs.kotlinx.coroutines.play.services)
    implementation(libs.androidx.work.runtime)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(libs.okhttp.mockwebserver)
}

/**
 * 配布用成果物（`build/dist/agent-desk.apk` + `version.json`）を作る。本番デプロイ（deploy/prod/deploy-develop.sh）と
 * `pnpm build:android` がこれを `dist/public/pwa/android/` へ置き、バックエンドが `/android/agent-desk.apk` 等で配信する
 * （PWA の設定画面からダウンロードできる）。
 */
tasks.register("exportApk") {
    group = "distribution"
    description = "Copies the release APK and its version.json to build/dist."
    dependsOn("assembleRelease")
    val outDir = layout.buildDirectory.dir("dist")
    val apkDir = layout.buildDirectory.dir("outputs/apk/release")
    val versionName = android.defaultConfig.versionName
    val versionCode = appVersionCode
    inputs.dir(apkDir)
    inputs.property("versionName", versionName.orEmpty())
    inputs.property("versionCode", versionCode)
    outputs.dir(outDir)
    doLast {
        val apk = apkDir.get().asFile.listFiles { f -> f.extension == "apk" }?.singleOrNull()
            ?: error("release APK not found in ${apkDir.get().asFile}")
        val dir = outDir.get().asFile.apply { deleteRecursively(); mkdirs() }
        val target = dir.resolve("agent-desk.apk")
        apk.copyTo(target, overwrite = true)
        dir.resolve("version.json").writeText(
            """{"versionName":"$versionName","versionCode":$versionCode,"size":${target.length()}}""" + "\n",
        )
    }
}
