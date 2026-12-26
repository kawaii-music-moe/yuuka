pluginManagement {
    repositories {
        google()
        mavenCentral()
        // Maven Central が CI のランナーを断ることがあるため、Google の公開ミラーを予備にする。
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // Maven Central が CI のランナーを断ることがあるため、Google の公開ミラーを予備にする。
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
    }
}

rootProject.name = "agent-desk-android"
include(":app")
// Pixel Watch などの Wear OS 用クライアント（スマホのアプリ経由でサーバーとやり取りする）。
include(":wear")
// wear-protocol/ はモジュールではなく、:app と :wear の両方がコンパイルする共通のソース（各モジュールの sourceSets で読み込む）。
