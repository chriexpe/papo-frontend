plugins { alias(libs.plugins.android.library) }

abstract class GenerateSdkBindings : Exec() {
    @get:OutputDirectory abstract val nativeOutput: DirectoryProperty
    @get:OutputDirectory abstract val kotlinOutput: DirectoryProperty
}

// The application's -PpapoAbis selects the same ABIs for its single SDK image.
val sdkAbis =
    providers
        .gradleProperty("papoSdkAbis")
        .orElse(providers.gradleProperty("papoAbis"))
        .orElse("arm64-v8a,x86_64")
        .get()
        .split(',')
        .map(String::trim)
        .distinct()

require(sdkAbis.isNotEmpty() && sdkAbis.all { it in setOf("arm64-v8a", "x86_64") }) {
    "papoSdkAbis must contain arm64-v8a and/or x86_64"
}

android {
    namespace = "com.papo.sdk"
    compileSdk = 37
    ndkVersion = "30.0.16248370"
    defaultConfig {
        minSdk = 31
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += sdkAbis }
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

listOf("debug", "release").forEach { variant ->
    val suffix = variant.replaceFirstChar { it.uppercase() }
    val nativeDirectory = layout.buildDirectory.dir("native/$variant")
    val generatedDirectory = layout.buildDirectory.dir("generated/uniffi/$variant")
    val bindings =
        tasks.register<GenerateSdkBindings>("generate${suffix}SdkBindings") {
            group = "build"
            description = "Build and bind the production SDK native image for $variant"
            workingDir(rootProject.file(".."))
            inputs.files(rootProject.file("../Cargo.toml"), rootProject.file("../Cargo.lock"))
            inputs.files(
                fileTree(rootProject.file("../crates/sdk")) {
                    include(
                        "**/Cargo.toml",
                        "**/Cargo.lock",
                        "**/build.rs",
                        "**/src/**",
                        "**/uniffi.toml",
                    )
                }
            )
            inputs.files(fileTree(rootProject.file("../crates/papo-call")))
            inputs.file(rootProject.file("../scripts/papo-sdk-android.sh"))
            inputs.property("abis", sdkAbis)
            inputs.property("profile", variant)
            nativeOutput.set(nativeDirectory)
            kotlinOutput.set(generatedDirectory)
            commandLine(
                "bash",
                "scripts/papo-sdk-android.sh",
                variant,
                nativeDirectory.get().asFile.absolutePath,
                generatedDirectory.get().asFile.absolutePath,
                sdkAbis.joinToString(","),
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
    // AGP 9's public variant API avoids the incompatible library DSL source-set cast and
    // carries the generation dependency directly into Kotlin compilation and JNI packaging.
    androidComponents.onVariants(androidComponents.selector().withBuildType(variant)) { component ->
        component.sources.kotlin?.addStaticSourceDirectory("src/shared/kotlin")
        component.sources.kotlin?.addGeneratedSourceDirectory(
            bindings,
            GenerateSdkBindings::kotlinOutput,
        )
        component.sources.jniLibs?.addGeneratedSourceDirectory(
            bindings,
            GenerateSdkBindings::nativeOutput,
        )
    }
}

dependencies {
    api(platform("androidx.compose:compose-bom:2026.09.00"))
    api("androidx.compose.runtime:runtime")
    api("androidx.lifecycle:lifecycle-runtime-ktx:2.9.4")
    api("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("net.java.dev.jna:jna:5.18.1@aar")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.10.2")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.10.2")
}

val sdkFormatter by configurations.creating

dependencies {
    sdkFormatter("com.facebook:ktfmt:0.64:with-dependencies") { isTransitive = false }
}

val sdkKotlinSources = fileTree("src") { include("**/*.kt") } + files("build.gradle.kts")

listOf("formatSdk", "checkSdkFormatting").forEach { taskName ->
    tasks.register<JavaExec>(taskName) {
        classpath = sdkFormatter
        mainClass.set("com.facebook.ktfmt.cli.Main")
        inputs.files(sdkKotlinSources)
        doFirst {
            args =
                listOf("--kotlinlang-style") +
                    (if (taskName.startsWith("check")) listOf("--dry-run", "--set-exit-if-changed")
                    else emptyList()) +
                    sdkKotlinSources.files.sortedBy { it.path }.map { it.absolutePath }
        }
    }
}

tasks.named("check") { dependsOn("checkSdkFormatting") }
