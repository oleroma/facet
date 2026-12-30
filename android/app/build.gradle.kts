import javax.inject.Inject
import org.gradle.api.file.FileSystemOperations
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

/** The repository, with the app itself in crates/app. */
val top = rootDir.resolve("..").canonicalFile
val rustOutput = layout.buildDirectory.dir("rust")

/** Rune's own Android sources come with the Rust crate, so that both are always of the same version. */
val runeSources = providers.exec {
    workingDir = top
    commandLine("cargo", "metadata", "--format-version", "1", "--locked")
}.standardOutput.asText.map { text ->
    val crates = (groovy.json.JsonSlurper().parseText(text) as Map<*, *>)["packages"] as List<*>
    val rune = crates.map { it as Map<*, *> }.single { it["name"] == "rune" }
    File(rune["manifest_path"] as String).resolveSibling("android/src/main/java")
}

android {
    namespace = "dev.facet.viewer"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "dev.facet.viewer"
        // Android 16 has the Java 17 library that JGit needs.
        minSdk = 36
        targetSdk = 36
        // The pipeline sets BUILD_NUMBER, 0 when it only fills the caches; Android's codes start at 1.
        val build = (System.getenv("BUILD_NUMBER")?.toIntOrNull() ?: 1).coerceAtLeast(1)
        versionCode = build
        versionName = "0.1.$build"
    }

    // The key lives outside the repo: the build hook passes it in ANDROID_KEYSTORE and friends, so
    // every build installs over the one before. Without them the build gets Android's debug key.
    signingConfigs {
        getByName("debug") {
            System.getenv("ANDROID_KEYSTORE")?.let { path ->
                storeFile = file(path)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        // The build the phone runs: not debuggable, so Android compiles it fully. Not minified,
        // because JGit finds its messages by class and field name.
        debug {
            isDebuggable = false
        }
    }

    sourceSets["main"].java.srcDir(runeSources)
    sourceSets["main"].jniLibs.srcDir(rustOutput)

    lint {
        checkReleaseBuilds = false
        lintConfig = file("lint.xml")
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }

    packaging {
        resources.excludes += setOf("META-INF/**", "OSGI-INF/**", "about.html", "plugin.properties")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

/** Builds the app itself, for phones. Cargo knows best what is up to date, so it always runs. */
abstract class CargoBuild @Inject constructor(private val exec: ExecOperations, private val files: FileSystemOperations) : DefaultTask() {
    @get:Internal abstract val repository: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Input abstract val version: Property<String>
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction
    fun build() {
        val tools = ndk.get().asFile.resolve("toolchains/llvm/prebuilt").listFiles()!!.single().resolve("bin")
        val clang = tools.resolve("clang").path
        val target = "--target=$TARGET$API"
        exec.exec {
            workingDir(repository)
            environment("CC_$TARGET", clang)
            environment("CXX_$TARGET", tools.resolve("clang++").path)
            environment("CFLAGS_$TARGET", target)
            environment("CXXFLAGS_$TARGET", target)
            // C++'s own library goes in, or the app would have to bring it as a file.
            environment("CXXSTDLIB_$TARGET", "c++_static")
            environment("AR_$TARGET", tools.resolve("llvm-ar").path)
            environment("CARGO_TARGET_${TARGET.uppercase().replace('-', '_')}_LINKER", clang)
            environment("CARGO_TARGET_${TARGET.uppercase().replace('-', '_')}_RUSTFLAGS", "-C link-arg=$target -C link-arg=-lc++abi")
            environment("FACET_VERSION", version.get())
            commandLine("cargo", "build", "--release", "--locked", "--package", "facet", "--lib", "--target", TARGET)
        }
        files.sync {
            from(repository.dir("build/target/$TARGET/release")) { include("libfacet_app.so") }
            into(output.dir("arm64-v8a"))
        }
    }

    private companion object {
        const val TARGET = "aarch64-linux-android"
        // The newest one this NDK has libraries for; older ones run on newer phones.
        const val API = 35
    }
}
val cargoBuild by tasks.registering(CargoBuild::class) {
    repository = top
    ndk = androidComponents.sdkComponents.ndkDirectory
    version = android.defaultConfig.versionName.orEmpty()
    output = rustOutput
    outputs.upToDateWhen { false }
}
// Only what packs the library needs it, so the unit tests and lint run without it.
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("JniLibFolders") }.configureEach { dependsOn(cargoBuild) }

dependencies {
    implementation("org.eclipse.jgit:org.eclipse.jgit:7.8.1.202611041320-r")
    testImplementation("junit:junit:4.13.2")
    // Android's org.json is a stub on the JVM.
    testImplementation("org.json:json:20240303")
}
