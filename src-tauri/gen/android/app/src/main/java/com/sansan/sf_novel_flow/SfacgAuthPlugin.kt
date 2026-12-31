package com.sansan.sf_novel_flow

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.PowerManager
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.Settings
import android.util.Base64
import android.util.Log
import android.webkit.CookieManager
import android.webkit.WebSettings
import androidx.core.content.ContextCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.util.concurrent.Executors

@InvokeArg
class WriteSessionCookieArgs { lateinit var cookie: String }

@InvokeArg
class WriteExportToUriArgs { lateinit var sourcePath: String; lateinit var uri: String }

@InvokeArg
class SaveTicketImageArgs { lateinit var fileName: String; lateinit var dataBase64: String }

@InvokeArg
class SetAutoSigninArgs { var enabled: Boolean = false }

@InvokeArg
class SetPeakRefreshRateArgs { var enabled: Boolean = true }

@InvokeArg
class CopyTextArgs { lateinit var text: String }

/**
 * 桥接 Android 端登录会话、系统权限、导出写入与相册保存能力的 Tauri 插件。
 */
@TauriPlugin(
    permissions = [
        Permission(
            strings = [
                Manifest.permission.READ_EXTERNAL_STORAGE,
                Manifest.permission.WRITE_EXTERNAL_STORAGE,
            ],
            alias = "externalStorage",
        ),
        Permission(
            strings = [Manifest.permission.POST_NOTIFICATIONS],
            alias = "notifications",
        ),
    ],
)
class SfacgAuthPlugin(private val activity: Activity) : Plugin(activity) {
    /** 串行文件 I/O 执行器，避免大体积导出与相册写入阻塞 Android 主线程触发 ANR。 */
    private val ioExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "sfacg-auth-io").apply { isDaemon = true }
    }
    @Command
    fun startOfficialLogin(invoke: Invoke) {
        val intent = Intent(activity, SfacgLoginActivity::class.java)
        startActivityForResult(invoke, intent, "onOfficialLoginFinished")
    }

    @ActivityCallback
    fun onOfficialLoginFinished(invoke: Invoke, result: androidx.activity.result.ActivityResult) {
        invoke.resolve(JSObject().put("completed", result.resultCode == Activity.RESULT_OK))
    }

    @Command
    fun readSessionCookie(invoke: Invoke) {
        invoke.resolve(JSObject().put("cookie", readSfacgSessionCookie()))
    }

    @Command
    fun writeSessionCookie(invoke: Invoke) {
        val cookie = invoke.parseArgs(WriteSessionCookieArgs::class.java).cookie
        val manager = CookieManager.getInstance()
        for (part in cookie.split(";")) {
            val pair = part.trim(); val separator = pair.indexOf('=')
            if (separator <= 0) continue
            val name = pair.substring(0, separator)
            if (name != ".SFCommunity" && name != "session_PC") continue
            for (url in SFACG_COOKIE_URLS) manager.setCookie(url, "$pair; Max-Age=$SESSION_MAX_AGE; Path=/; Secure")
        }
        manager.flush(); invoke.resolve()
    }

    @Command
    fun readAppSessionCookie(invoke: Invoke) {
        invoke.resolve(JSObject().put("cookie", readEncryptedPreference(activity, APP_SESSION_KEY)))
    }

    @Command
    fun writeAppSessionCookie(invoke: Invoke) {
        writeEncryptedPreference(
            activity,
            APP_SESSION_KEY,
            invoke.parseArgs(WriteSessionCookieArgs::class.java).cookie,
        )
        invoke.resolve()
    }

    @Command
    fun readOrCreateDeviceProfile(invoke: Invoke) {
        val profile = readOrCreateDeviceProfile(activity, WebSettings.getDefaultUserAgent(activity))
        invoke.resolve(
            JSObject()
                .put("deviceId", profile.deviceId)
                .put("sdk", profile.sdk)
                .put("abi", profile.abi)
                .put("manufacturer", profile.manufacturer)
                .put("originUa", profile.originUa)
                .put("webViewUA", profile.webViewUa)
        )
    }

    /**
     * 创建并返回应用专属外部目录（`Android/data/<包名>/files`）。
     *
     * 这个包目录只能由系统创建：应用进程自己 mkdir 会被 FUSE 拒绝，
     * 而 shell 建的目录属主是 shell、应用删不掉自己那份凭据。
     */
    @Command
    fun ensureAppFilesDir(invoke: Invoke) {
        val dir = activity.getExternalFilesDir(null)
        if (dir == null) {
            invoke.reject("无法创建应用专属外部目录")
            return
        }
        invoke.resolve(JSObject().put("dir", dir.absolutePath))
    }

    /** 把纯文本写入系统剪贴板。 */
    @Command
    fun copyToClipboard(invoke: Invoke) {
        try {
            val text = invoke.parseArgs(CopyTextArgs::class.java).text
            val manager =
                activity.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
            manager.setPrimaryClip(android.content.ClipData.newPlainText("SF Novel Flow", text))
            invoke.resolve()
        } catch (error: Exception) {
            invoke.reject(error.message ?: "无法复制到剪贴板")
        }
    }

    @Command
    fun setAutoSignin(invoke: Invoke) {
        val enabled = invoke.parseArgs(SetAutoSigninArgs::class.java).enabled
        AutoSigninScheduler.sync(activity.applicationContext, enabled)
        invoke.resolve()
    }

    /** Stores the refresh-rate preference and applies it to the running window. */
    @Command
    fun setPeakRefreshRate(invoke: Invoke) {
        val enabled = invoke.parseArgs(SetPeakRefreshRateArgs::class.java).enabled
        DisplayRefresh.setPeakEnabled(activity.applicationContext, enabled)
        activity.runOnUiThread { DisplayRefresh.apply(activity) }
        invoke.resolve()
    }

    /**
     * 请求通知权限，返回用户操作后的实际状态。
     *
     * Android 13 起走系统的授权框；更早的版本没有这个运行时权限，用户关通知只是把
     * AppOps 置为 ignore（请求权限会立刻「成功」但通知仍被丢弃），所以只能带用户去
     * 通知设置页手动打开。用户拒绝也不影响自动签到本身，只是收不到结果提醒。
     *
     * 别名解析不到时 Tauri 的 `requestPermissionForAliases` 直接返回、不回调，
     * 前端会永远等下去，所以这里先自检一次，解析不到就改走系统设置页。
     */
    @Command
    fun requestNotificationPermission(invoke: Invoke) {
        if (AutoSigninNotifier.canNotify(activity)) {
            invoke.resolve(JSObject().put("granted", true))
            return
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            openNotificationSettings(invoke)
            return
        }
        if (!isPermissionDeclared("notifications")) {
            Log.w("AutoSignin", "通知权限别名未声明，改为打开系统通知设置页")
            openNotificationSettings(invoke)
            return
        }
        requestPermissionForAlias("notifications", invoke, "onNotificationPermissionFinished")
    }

    @PermissionCallback
    fun onNotificationPermissionFinished(invoke: Invoke) {
        if (AutoSigninNotifier.canNotify(activity)) {
            invoke.resolve(JSObject().put("granted", true))
            return
        }
        // 拒绝并勾了「不再询问」后系统不会再弹框，只能去设置页打开。
        val canAsk =
            activity.shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
        if (!canAsk) {
            openNotificationSettings(invoke)
            return
        }
        invoke.resolve(JSObject().put("granted", false))
    }

    /**
     * 打开本应用的通知设置页，用户返回后回复真实状态。
     *
     * 通知设置页是 API 26 才有的，更早的版本退回应用详情页（其中的「通知」入口
     * 同样能开关通知）。
     */
    private fun openNotificationSettings(invoke: Invoke) {
        val intent =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
            } else {
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
                    .setData(Uri.parse("package:${activity.packageName}"))
            }
        try {
            startActivityForResult(invoke, intent, "onNotificationSettingsFinished")
        } catch (error: Exception) {
            invoke.reject("无法打开通知设置：${error.message}")
        }
    }

    @Suppress("UNUSED_PARAMETER")
    @ActivityCallback
    fun onNotificationSettingsFinished(
        invoke: Invoke,
        _result: androidx.activity.result.ActivityResult,
    ) {
        invoke.resolve(JSObject().put("granted", AutoSigninNotifier.canNotify(activity)))
    }

    /**
     * 打开本应用的系统详情页。
     *
     * 厂商的自启动页是私有 Activity、名字随系统版本变化，按品牌枚举并不可靠；
     * 系统详情页在所有 Android 上都存在，由用户在其中找到「自启动」开关。
     * 实测该开关不在详情页首屏，而在「权限 → 查看所有权限 → 自启动」，前端跳转后
     * 会补一句路径提示。
     *
     * 是否已授权无法查询（没有 API、没有 ContentProvider），因此这里不做任何校验。
     */
    @Command
    fun openAppSettings(invoke: Invoke) {
        try {
            activity.startActivity(
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
                    .setData(Uri.parse("package:${activity.packageName}")),
            )
            invoke.resolve()
        } catch (error: Exception) {
            invoke.reject("无法打开应用设置：${error.message}")
        }
    }

    /**
     * 读取后台运行相关权限的当前状态。
     *
     * 只包含能查询的两项：通知权限与电池优化白名单。厂商的自启动开关没有读取接口，
     * 由前端固定视为「需要用户自行开启」，不参与这里的判断。
     */
    @Command
    fun readBackgroundPermissions(invoke: Invoke) {
        invoke.resolve(
            JSObject()
                .put("notifications", AutoSigninNotifier.canNotify(activity))
                .put("batteryOptimizations", isIgnoringBatteryOptimizations()),
        )
    }

    /**
     * 申请加入电池优化白名单。
     *
     * 系统弹窗由用户确认，结果无法直接读取，因此回到应用后再查一次
     * `isIgnoringBatteryOptimizations`。部分 ROM 不认这个 Intent，退回到电池优化列表页。
     */
    @Command
    fun requestIgnoreBatteryOptimizations(invoke: Invoke) {
        if (isIgnoringBatteryOptimizations()) {
            invoke.resolve(JSObject().put("granted", true))
            return
        }
        val packageUri = Uri.parse("package:${activity.packageName}")
        try {
            startActivityForResult(
                invoke,
                Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, packageUri),
                "onIgnoreBatteryOptimizationsFinished",
            )
        } catch (_: ActivityNotFoundException) {
            try {
                startActivityForResult(
                    invoke,
                    Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS),
                    "onIgnoreBatteryOptimizationsFinished",
                )
            } catch (error: Exception) {
                invoke.reject("无法打开电池优化设置：${error.message}")
            }
        }
    }

    @Suppress("UNUSED_PARAMETER")
    @ActivityCallback
    fun onIgnoreBatteryOptimizationsFinished(
        invoke: Invoke,
        _result: androidx.activity.result.ActivityResult,
    ) {
        invoke.resolve(JSObject().put("granted", isIgnoringBatteryOptimizations()))
    }

    /** Android 6 起才有电池优化；更早的版本不存在这个限制。 */
    private fun isIgnoringBatteryOptimizations(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return true
        val manager = activity.getSystemService(Context.POWER_SERVICE) as PowerManager
        return manager.isIgnoringBatteryOptimizations(activity.packageName)
    }

    /** 同时清除 App 凭证与网页登录的全部 Cookie。 */
    @Command
    fun clearSessionCookie(invoke: Invoke) {
        clearAppSessionPreference()
        clearWebSessionCookie(invoke)
    }

    /** 只清除 App 凭证；网页登录在 WebView 中，不受影响。 */
    @Command
    fun clearAppSessionCookie(invoke: Invoke) {
        clearAppSessionPreference()
        invoke.resolve()
    }

    /** 清除网页登录 Cookie，完成后才回复，避免前端立刻又读到旧会话。 */
    @Command
    fun clearWebSessionCookie(invoke: Invoke) {
        activity.runOnUiThread {
            clearWebViewCookies { invoke.resolve() }
        }
    }

    private fun clearAppSessionPreference() {
        activity.getSharedPreferences(DEVICE_PREFS, Activity.MODE_PRIVATE)
            .edit().remove(APP_SESSION_KEY).apply()
    }

    @Command
    fun ensureExternalStorageAccess(invoke: Invoke) {
        if (hasExternalStorageAccess()) {
            invoke.resolve(JSObject().put("granted", true))
            return
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            invoke.resolve(JSObject().put("granted", false))
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            requestAllFilesAccess(invoke)
        } else {
            requestPermissionForAliases(
                arrayOf("externalStorage"),
                invoke,
                "onExternalStoragePermissionFinished",
            )
        }
    }

    @PermissionCallback
    fun onExternalStoragePermissionFinished(invoke: Invoke) {
        invoke.resolve(JSObject().put("granted", hasExternalStorageAccess()))
    }

    @Suppress("UNUSED_PARAMETER")
    @ActivityCallback
    fun onAllFilesAccessFinished(
        invoke: Invoke,
        _result: androidx.activity.result.ActivityResult,
    ) {
        invoke.resolve(JSObject().put("granted", hasExternalStorageAccess()))
    }

    /**
     * 在后台线程将本地导出文件复制到系统文档选择器返回的 SAF `Uri`。
     *
     * @param invoke Tauri 调用上下文，参数包含源文件路径 `sourcePath` 与目标 `uri`。
     */
    @Command
    fun writeExportToUri(invoke: Invoke) {
        val args = try {
            invoke.parseArgs(WriteExportToUriArgs::class.java)
        } catch (error: Exception) {
            invoke.reject(error.message ?: "导出参数无效")
            return
        }
        val appContext = activity.applicationContext
        ioExecutor.execute {
            try {
                val target = Uri.parse(args.uri)
                appContext.contentResolver.openOutputStream(target, "w")?.use { output ->
                    FileInputStream(args.sourcePath).use { input -> input.copyTo(output) }
                } ?: throw IOException("无法打开系统保存位置")
                invoke.resolve()
            } catch (error: Throwable) {
                invoke.reject(error.message ?: "无法写入系统保存位置")
            }
        }
    }

    /**
     * 在后台线程将 Base64 编码的 PNG 纪念票写入系统相册（`Pictures/SF Novel Flow`）。
     *
     * 文件名大小写无关地规范化 `.png` 后缀；Android 10+ 走 `MediaStore`，
     * 更早版本校验存储权限后写入公共图片目录并触发媒体扫描。
     *
     * @param invoke Tauri 调用上下文，参数包含 `fileName` 与 `dataBase64`。
     */
    @Command
    fun saveImageToGallery(invoke: Invoke) {
        val args = try {
            invoke.parseArgs(SaveTicketImageArgs::class.java)
        } catch (error: Exception) {
            invoke.reject(error.message ?: "保存图片参数无效")
            return
        }
        val appContext = activity.applicationContext
        ioExecutor.execute {
            try {
                val bytes = Base64.decode(args.dataBase64, Base64.DEFAULT)
                val rawName = args.fileName
                    .substringAfterLast('/')
                    .substringAfterLast('\\')
                    .replace("..", "_")
                    .trim()
                    .ifEmpty { "月票纪念票" }
                val stem = rawName.replace(PNG_SUFFIX_REGEX, "").ifEmpty { "月票纪念票" }
                val fileName = "$stem.png"
                val resolver = appContext.contentResolver
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    val values = ContentValues().apply {
                        put(MediaStore.Images.Media.DISPLAY_NAME, fileName)
                        put(MediaStore.Images.Media.MIME_TYPE, "image/png")
                        put(
                            MediaStore.Images.Media.RELATIVE_PATH,
                            "${Environment.DIRECTORY_PICTURES}/SF Novel Flow",
                        )
                        put(MediaStore.Images.Media.IS_PENDING, 1)
                    }
                    val collection = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
                    val uri = resolver.insert(collection, values)
                        ?: throw IOException("无法创建相册图片")
                    try {
                        resolver.openOutputStream(uri)?.use { output -> output.write(bytes) }
                            ?: throw IOException("无法写入相册图片")
                        values.clear()
                        values.put(MediaStore.Images.Media.IS_PENDING, 0)
                        resolver.update(uri, values, null, null)
                    } catch (error: Throwable) {
                        resolver.delete(uri, null, null)
                        throw error
                    }
                    invoke.resolve()
                } else {
                    if (ContextCompat.checkSelfPermission(
                            appContext,
                            Manifest.permission.WRITE_EXTERNAL_STORAGE,
                        ) != PackageManager.PERMISSION_GRANTED
                    ) {
                        invoke.reject("保存到相册需要存储权限，请先在应用设置中允许")
                        return@execute
                    }
                    val directory = File(
                        Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES),
                        "SF Novel Flow",
                    )
                    if (!directory.exists() && !directory.mkdirs()) {
                        throw IOException("无法创建相册目录")
                    }
                    var target = File(directory, fileName)
                    var suffix = 1
                    while (target.exists()) {
                        target = File(directory, "${stem}_$suffix.png")
                        suffix += 1
                    }
                    target.writeBytes(bytes)
                    MediaScannerConnection.scanFile(
                        appContext,
                        arrayOf(target.absolutePath),
                        arrayOf("image/png"),
                        null,
                    )
                    invoke.resolve()
                }
            } catch (error: Throwable) {
                invoke.reject(error.message ?: "无法保存纪念票到相册")
            }
        }
    }

    @Command
    fun openDownloadDirectory(invoke: Invoke) {
        try {
            val downloadRoot = Environment.getExternalStorageDirectory()
            val directory = File(downloadRoot, "Download/SF Novel Flow")
            if (!directory.exists() && !directory.mkdirs()) {
                throw java.io.IOException("无法创建下载目录")
            }
            val documentId = "primary:${directory.relativeTo(downloadRoot).invariantSeparatorsPath}"
            val uri = DocumentsContract.buildDocumentUri(EXTERNAL_STORAGE_AUTHORITY, documentId)
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, DocumentsContract.Document.MIME_TYPE_DIR)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)
            }
            try {
                activity.startActivity(intent)
            } catch (_: ActivityNotFoundException) {
                val picker = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                    putExtra(DocumentsContract.EXTRA_INITIAL_URI, uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)
                }
                activity.startActivity(picker)
            }
            invoke.resolve()
        } catch (error: Exception) {
            invoke.reject(error.message ?: "无法打开系统文件管理器")
        }
    }

    private fun hasExternalStorageAccess(): Boolean = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> Environment.isExternalStorageManager()
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ->
            ContextCompat.checkSelfPermission(
                activity,
                Manifest.permission.WRITE_EXTERNAL_STORAGE,
            ) == PackageManager.PERMISSION_GRANTED
        else -> true
    }

    private fun requestAllFilesAccess(invoke: Invoke) {
        val packageUri = Uri.parse("package:${activity.packageName}")
        val appSettings = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, packageUri)
        try {
            startActivityForResult(invoke, appSettings, "onAllFilesAccessFinished")
        } catch (_: ActivityNotFoundException) {
            try {
                startActivityForResult(
                    invoke,
                    Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
                    "onAllFilesAccessFinished",
                )
            } catch (_: ActivityNotFoundException) {
                invoke.resolve(JSObject().put("granted", false))
            }
        }
    }

    private fun readSfacgSessionCookie(): String? {
        val cookiePairs = linkedMapOf<String, String>(); val manager = CookieManager.getInstance()
        for (url in SFACG_COOKIE_URLS) for (part in (manager.getCookie(url) ?: "").split(";")) {
            val pair = part.trim(); val separator = pair.indexOf('=')
            if (separator <= 0) continue
            val name = pair.substring(0, separator)
            val value = pair.substring(separator + 1)
            // 删除 Cookie 留下的空值不是会话，旧版本曾把它当成已登录。
            if (value.isEmpty()) continue
            if (name == ".SFCommunity" || name == "session_PC") cookiePairs[name] = value
        }
        if (!cookiePairs.containsKey(".SFCommunity")) return null
        return cookiePairs.entries.joinToString("; ") { (name, value) -> "$name=$value" }
    }

    private companion object {
        val SFACG_COOKIE_URLS = arrayOf("https://book.sfacg.com/", "https://api.sfacg.com/", "https://m.sfacg.com/login")
        const val SESSION_MAX_AGE = 30 * 24 * 60 * 60
        const val EXTERNAL_STORAGE_AUTHORITY = "com.android.externalstorage.documents"
        val PNG_SUFFIX_REGEX = Regex("\\.png$", RegexOption.IGNORE_CASE)
    }
}

/**
 * 清空本应用 WebView 的全部 Cookie，完成后回调。
 *
 * 逐主机 `setCookie(Max-Age=0)` 删不掉 `.sfacg.com` 的域 Cookie：不带 `Domain`
 * 的删除只会新建同名主机 Cookie，旧值仍会被 `getCookie` 读到。QQ 的 ptlogin 域
 * Cookie 还会让授权页自动带出上次账号，所以退出登录时统一清空整个 Cookie 罐。
 * 回调运行在调用方线程的 Looper 上，因此调用方须在主线程调用。
 */
internal fun clearWebViewCookies(onDone: () -> Unit) {
    val manager = CookieManager.getInstance()
    manager.removeAllCookies { _ ->
        manager.flush()
        Log.d("SfacgAuth", "WebView cookies cleared")
        onDone()
    }
}
