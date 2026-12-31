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
    implementation("com.android.tools.build:gradle:9.5.3")
    // The one the app is built with: what is here comes before ../build.gradle.kts, and the
    // Android plugin asks for an older one.
    runtimeOnly("org.jetbrains.kotlin:kotlin-gradle-plugin:2.5.0")
}

