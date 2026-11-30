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
