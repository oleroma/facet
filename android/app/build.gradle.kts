plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

/** The page that Vite builds, the same one the Windows app shows. */
val page = rootDir.resolve("../build/dist")

android {
    namespace = "dev.facet.viewer"
    compileSdk = 36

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

    sourceSets["main"].assets.srcDir(page)

    lint {
        checkReleaseBuilds = false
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

val checkPage by tasks.registering {
    val index = page.resolve("index.html")
    doLast {
        if (!index.exists()) throw GradleException("The page is missing: run \"npm run build\" in the repository first.")
    }
}
// Only what packs the page needs it, so the unit tests and lint run without it.
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("Assets") }.configureEach { dependsOn(checkPage) }

dependencies {
    implementation("org.eclipse.jgit:org.eclipse.jgit:7.8.1.202611041320-r")
    testImplementation("junit:junit:4.13.2")
    // Android's org.json is a stub on the JVM.
    testImplementation("org.json:json:20240303")
}
