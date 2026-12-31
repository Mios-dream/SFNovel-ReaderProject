package com.sansan.sf_novel_flow

import android.app.Activity
import android.content.Context
import android.os.Build

/**
 * 同步 Android 窗口的刷新率偏好。
 *
 * 默认情况下 Android 普通窗口按 60Hz 驱动，在高刷屏上滚动会出现帧率阶梯感。
 * 此处缓存一份轻量偏好，使窗口在 Rust 初始化之前就能应用目标刷新率；设置变更时由 Rust 同步覆盖。
 */
object DisplayRefresh {
    private const val PREFS = "sf_display"
    private const val KEY_PEAK = "peak_refresh_rate"

    /**
     * 读取用户是否启用最高刷新率，默认开启。
     *
     * @param context 应用上下文。
     * @return 启用高刷时返回 `true`，锁定 60Hz 时返回 `false`。
     */
    fun isPeakEnabled(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_PEAK, true)

    /**
     * 持久化刷新率偏好，不直接修改运行中窗口属性。
     *
     * @param context 应用上下文。
     * @param enabled 是否启用最高刷新率。
     */
    fun setPeakEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putBoolean(KEY_PEAK, enabled).apply()
    }

    /**
     * 将已保存的刷新率偏好应用到目标窗口，须在主线程调用。
     *
     * @param activity 目标窗口宿主 Activity。
     */
    fun apply(activity: Activity) {
        val target = if (isPeakEnabled(activity)) peakRate(activity) else 60f
        activity.window.attributes = activity.window.attributes.apply {
            @Suppress("DEPRECATION")
            preferredRefreshRate = target
        }
    }

    /**
     * 计算与当前显示模式相同物理分辨率下的最高刷新率；获取不到显示对象时返回 `0f`。
     *
     * 限定同物理分辨率可避免多分辨率面板选中低分辨率高刷模式导致显示切换闪烁。
     *
     * @param activity 当前窗口所属 Activity。
     * @return 目标刷新率（Hz），`0f` 表示由系统自行决定。
     */
    private fun peakRate(activity: Activity): Float {
        val current = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            activity.display
        } else {
            @Suppress("DEPRECATION")
            activity.windowManager.defaultDisplay
        } ?: return 0f
        val activeMode = current.mode
        val sameResolutionModes = current.supportedModes.filter { mode ->
            mode.physicalWidth == activeMode.physicalWidth &&
                mode.physicalHeight == activeMode.physicalHeight
        }
        return sameResolutionModes.maxByOrNull { it.refreshRate }?.refreshRate
            ?: activeMode.refreshRate
    }
}
