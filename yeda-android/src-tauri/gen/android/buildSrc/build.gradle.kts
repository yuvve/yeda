plugins {
    `kotlin-dsl`
}

gradlePlugin {
    plugins {
        create("pluginsForCoolKids") {
            id = "rust"
            implementationClass = "RustPlugin"
        }
    }
}

repositories {
    google()
    mavenCentral()
}

dependencies {
    compileOnly(gradleApi())
    implementation("com.android.tools.build:gradle:9.3.1")
    // AGP's Kotlin plugin on the buildSrc classpath takes precedence over the app buildscript.
    runtimeOnly("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.20")
}

