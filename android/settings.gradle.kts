pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "Papo"
include(":compose", ":sdk", ":sdk-proof", ":sdk-native-proof", ":video-proof")
