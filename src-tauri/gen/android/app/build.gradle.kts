import java.io.File
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

val signingProperties = Properties().apply {
    val propFile = rootProject.file("keystore.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

/**
 * 优先从环境变量读取 Android 签名参数，缺失时回退到 `keystore.properties`。
 *
 * CI 侧直接通过环境变量传入密码，避免将含反斜杠等特殊字符的密码写入 `.properties` 文件引发转义异常。
 */
fun resolveSigningValue(envName: String, propName: String): String? =
    System.getenv(envName)?.takeIf { it.isNotBlank() }
        ?: signingProperties.getProperty(propName)?.takeIf { it.isNotBlank() }

val releaseStoreFilePath = resolveSigningValue("ANDROID_KEYSTORE_FILE", "storeFile")
val releaseStorePassword = resolveSigningValue("ANDROID_KEYSTORE_PASSWORD", "storePassword")
val releaseKeyAlias = resolveSigningValue("ANDROID_KEY_ALIAS", "keyAlias")
val releaseKeyPassword = resolveSigningValue("ANDROID_KEY_PASSWORD", "keyPassword")
val releaseStoreFile: File? = releaseStoreFilePath?.let { path ->
    val candidate = File(path)
    if (candidate.isAbsolute) candidate else rootProject.file(path)
}
val hasReleaseSigning = releaseStoreFile != null &&
    releaseStoreFile.isFile &&
    !releaseStorePassword.isNullOrBlank() &&
    !releaseKeyAlias.isNullOrBlank() &&
    !releaseKeyPassword.isNullOrBlank()

android {
    compileSdk = 36
    namespace = "com.sansan.sf_novel_flow"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.sansan.sf_novel_flow"
        minSdk = 24
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        create("release") {
            if (hasReleaseSigning) {
                storeFile = releaseStoreFile
                storePassword = releaseStorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }
    buildTypes {
        getByName("debug") {
            // 本机配有发布 keystore 时复用发布签名，便于真机覆盖安装 release 包保留会话；
            // 无私有 keystore 时自动回退系统 debug 签名，方便其他开发者直接构建调试包。
            signingConfig = if (hasReleaseSigning) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.getByName("release")
            // 关闭 R8：本项目大量依赖「按名字找类」——Tauri 插件用字符串加载类名、
            // JNI 用 Java_ 前缀符号名、注解在运行时反射读取、ONNX Runtime 用
            // FindClass 找包装类。当前优先稳定性，不执行代码混淆与裁剪。
            isMinifyEnabled = false
            // 保留 ProGuard 规则文件声明，以便将来开启 isMinifyEnabled 时直接生效；
            // 当前 isMinifyEnabled = false，构建期间不会执行裁剪。
            proguardFiles(
                *fileTree(".") { include("**/*.pro") }
                    .plus(getDefaultProguardFile("proguard-android-optimize.txt"))
                    .toList().toTypedArray()
            )
        }
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
    buildFeatures {
        buildConfig = true
    }
    androidResources {
        // 保持 ONNX 模型未压缩，使 AssetManager.openFd 可 O(1) 读取长度，避免每次初始化全量解压 21MB。
        noCompress += "onnx"
    }
}

gradle.taskGraph.whenReady {
    val requiresReleaseSigning = allTasks.any { task ->
        task.path.startsWith("${project.path}:")
            && task.name.contains("Release")
            && (task.name.startsWith("assemble")
                || task.name.startsWith("bundle")
                || task.name.startsWith("package")
                || task.name.startsWith("validateSigning"))
    }
    if (requiresReleaseSigning) {
        check(hasReleaseSigning) {
            "Android Release 构建缺少完整的签名凭证：请配置 keystore.properties 或环境变量 " +
                "ANDROID_KEYSTORE_FILE / ANDROID_KEYSTORE_PASSWORD / ANDROID_KEY_ALIAS / ANDROID_KEY_PASSWORD，" +
                "并确认 keystore 文件存在。"
        }
    }
}

val ocrAssetsDirectory = file("../../../resources")
val recognitionModel = file("$ocrAssetsDirectory/ocr-models/PP-OCRv6_rec_small.onnx")
val generatedOcrAssetsDirectory = layout.buildDirectory.dir("generated/ocr-assets").get().asFile

android.sourceSets.getByName("main").assets.srcDir(generatedOcrAssetsDirectory)

tasks.register("verifyOcrRecognitionModel") {
    doLast {
        check(recognitionModel.isFile) {
            "OCR recognition model is missing. Download PP-OCRv6_rec_small.onnx as documented in README.md."
        }
    }
}

tasks.register<Sync>("prepareOcrAssets") {
    dependsOn("verifyOcrRecognitionModel")
    from(recognitionModel) {
        into("ocr-models")
    }
    into(generatedOcrAssetsDirectory)
}

tasks.named("preBuild").configure {
    dependsOn("prepareOcrAssets")
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    implementation("androidx.work:work-runtime:2.10.5")
    implementation("com.microsoft.onnxruntime:onnxruntime-android:1.31.0")
    implementation("pl.droidsonroids.gif:android-gif-drawable:1.2.29")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = "tauri.build.gradle.kts")
