plugins { alias(libs.plugins.android.application) }

val nativeDirectory = layout.buildDirectory.dir("native").get().asFile
val generatedDirectory = layout.buildDirectory.dir("generated/uniffi").get().asFile

android {
    namespace = "io.github.chriexpe.papo.sdknativeproof"
    compileSdk = 37
    ndkVersion = "30.0.16248370"
    defaultConfig {
        applicationId = "io.github.chriexpe.papo.sdknativeproof"
        minSdk = 31
        targetSdk = 37
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += "x86_64" }
    }
    sourceSets["main"].kotlin.srcDir(generatedDirectory)
    sourceSets["main"].kotlin.srcDir("../sdk/src/main/java")
    sourceSets["main"].kotlin.srcDir("../sdk/src/shared/kotlin")
    sourceSets["main"].jniLibs.srcDir(nativeDirectory)
    sourceSets["androidTest"].kotlin.srcDir("../sdk/src/proof/kotlin")
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// The loopback server and fixed native sample are never a production release variant.
androidComponents.beforeVariants { it.enable = it.buildType == "debug" }

val generateNativeProofBindings =
    tasks.register<Exec>("generateNativeProofBindings") {
        workingDir(rootProject.file(".."))
        inputs.files(rootProject.file("../Cargo.toml"), rootProject.file("../Cargo.lock"))
        inputs.files(
            fileTree(rootProject.file("../crates/sdk")) {
                include("**/Cargo.toml", "**/build.rs", "**/src/**", "**/uniffi.toml")
            }
        )
        inputs.files(fileTree(rootProject.file("../crates/papo-call")))
        inputs.file(rootProject.file("../scripts/papo-sdk-android.sh"))
        outputs.dir(nativeDirectory)
        outputs.dir(generatedDirectory)
        commandLine(
            "bash",
            "scripts/papo-sdk-android.sh",
            "debug",
            nativeDirectory.absolutePath,
            generatedDirectory.absolutePath,
            "x86_64",
            "integration-proof",
        )
        doFirst {
            environment(
                "ANDROID_NDK_HOME",
                androidComponents.sdkComponents.sdkDirectory
                    .get()
                    .asFile
                    .resolve("ndk/${android.ndkVersion}")
                    .absolutePath,
            )
        }
    }

tasks.named("preBuild") { dependsOn(generateNativeProofBindings) }

dependencies {
    implementation("net.java.dev.jna:jna:5.18.1@aar")
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.runtime:runtime")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.9.4")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
}

val nativeProofFormatter by configurations.creating

dependencies {
    nativeProofFormatter("com.facebook:ktfmt:0.64:with-dependencies") { isTransitive = false }
}

val nativeProofKotlinSources = fileTree("src") { include("**/*.kt") } + files("build.gradle.kts")

listOf("formatSdkNativeProof", "checkSdkNativeProofFormatting").forEach { taskName ->
    tasks.register<JavaExec>(taskName) {
        classpath = nativeProofFormatter
        mainClass.set("com.facebook.ktfmt.cli.Main")
        inputs.files(nativeProofKotlinSources)
        doFirst {
            args =
                listOf("--kotlinlang-style") +
                    (if (taskName.startsWith("check")) listOf("--dry-run", "--set-exit-if-changed")
                    else emptyList()) +
                    nativeProofKotlinSources.files.sortedBy { it.path }.map { it.absolutePath }
        }
    }
}
