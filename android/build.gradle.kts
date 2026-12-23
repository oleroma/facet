plugins {
    id("com.android.application") version "8.13.0" apply false
    id("org.jetbrains.kotlin.android") version "2.2.20" apply false
}

// Everything built goes in the repo's build/ folder, like the Windows app's files.
layout.buildDirectory = rootDir.resolve("../build/android")
subprojects {
    layout.buildDirectory = rootDir.resolve("../build/android/$name")
}
