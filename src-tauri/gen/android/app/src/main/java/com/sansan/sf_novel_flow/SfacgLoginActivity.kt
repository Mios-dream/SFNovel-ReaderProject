package com.sansan.sf_novel_flow

import android.annotation.SuppressLint
import android.app.Activity
import android.net.Uri
import android.os.Bundle
import android.os.Message
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.appcompat.app.AppCompatActivity

/**
 * 承载 SF 官方网页登录流程的独立 WebView 页面。
 *
 * 页面不读取密码、不注入脚本，仅在官方域名写下有效的 `.SFCommunity` 会话 Cookie 后结束并返回成功。
 */
class SfacgLoginActivity : AppCompatActivity() {
    private lateinit var container: FrameLayout
    private lateinit var webView: WebView
    private val extraWebViews = mutableListOf<WebView>()

    /**
     * 初始化登录 WebView 与 OAuth 弹窗容器。
     *
     * 首次启动先清空残留 Cookie，避免旧会话导致第一屏直接判定已登录或 QQ 自动带出旧账号；
     * Activity 重建时跳过清理，以免打断进行中的第三方授权。
     *
     * @param savedInstanceState Activity 重建时恢复的系统状态。
     */
    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        CookieManager.getInstance().setAcceptCookie(true)
        container = FrameLayout(this)
        webView = createWebView()
        container.addView(
            webView,
            ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        setContentView(container)
        if (savedInstanceState == null) {
            clearWebViewCookies {
                if (!isFinishing && !isDestroyed) webView.loadUrl(OFFICIAL_LOGIN_URL)
            }
        } else {
            webView.loadUrl(OFFICIAL_LOGIN_URL)
        }
    }

    /**
     * 创建已完成安全加固的登录 WebView。
     *
     * 禁用本地文件与 ContentProvider 访问；仅放行 HTTPS、`about:blank` 与
     * `http://passport.sfacg.com`（兼容第三方 OAuth 旧版 HTTP/iframe 回调，与桌面端保持一致）。
     *
     * @return 配置完成的 WebView 实例。
     */
    @SuppressLint("SetJavaScriptEnabled")
    private fun createWebView(): WebView {
        return WebView(this).apply {
            overScrollMode = View.OVER_SCROLL_NEVER
            isVerticalScrollBarEnabled = false
            isHorizontalScrollBarEnabled = false
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            settings.mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            settings.javaScriptCanOpenWindowsAutomatically = true
            settings.setSupportMultipleWindows(true)
            // QQ 互联按 UA 分流：移动 UA 只提供「拉起手机 QQ」的一键登录，而手机 QQ
            // 会把授权结果显式交给系统浏览器，本 WebView 拿不到 Cookie。桌面 UA 下
            // 授权页改为在 iframe 内完成，回调仍落在同一个 WebView。
            settings.userAgentString = DESKTOP_USER_AGENT
            webViewClient = object : WebViewClient() {
                /**
                 * 过滤登录导航：放行 HTTPS、`about:blank` 与 `http://passport.sfacg.com`，
                 * 拒绝其余所有明文 HTTP 与自定义协议，避免覆写 iframe 或把 POST 回调降级为 GET。
                 *
                 * @param view 发起跳转的 WebView。
                 * @param request 目标请求信息。
                 * @return 返回 `true` 表示拦截原始导航，`false` 表示继续加载。
                 */
                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                    val url = request.url
                    return when (url.scheme?.lowercase()) {
                        "https" -> false
                        "http" -> url.host?.lowercase() != "passport.sfacg.com"
                        "about" -> url.toString() != "about:blank"
                        else -> true
                    }
                }

                /**
                 * 页面加载完成后检查 SF 域名下是否已写入有效会话 Cookie。
                 *
                 * @param view 完成加载的 WebView。
                 * @param url 当前完成加载的页面地址。
                 */
                override fun onPageFinished(view: WebView, url: String) {
                    super.onPageFinished(view, url)
                    finishWhenSessionCookieExists(url)
                }
            }
            webChromeClient = object : WebChromeClient() {
                /**
                 * 承接 QQ / 微信等第三方 OAuth 弹窗。
                 *
                 * @return 弹窗挂载成功返回 `true`，消息无效时返回 `false`。
                 */
                override fun onCreateWindow(
                    view: WebView,
                    isDialog: Boolean,
                    isUserGesture: Boolean,
                    resultMsg: Message,
                ): Boolean {
                    val transport = (resultMsg.obj as? WebView.WebViewTransport) ?: return false
                    val popup = createWebView()
                    extraWebViews.add(popup)
                    container.addView(
                        popup,
                        ViewGroup.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.MATCH_PARENT,
                        ),
                    )
                    transport.webView = popup
                    resultMsg.sendToTarget()
                    return true
                }

                /** 关闭第三方授权弹窗并立即回收其 WebView 资源。 */
                override fun onCloseWindow(window: WebView) {
                    if (window === webView) return
                    container.removeView(window)
                    extraWebViews.remove(window)
                    window.stopLoading()
                    window.destroy()
                }
            }
        }
    }

    /**
     * 仅在 SF 域名下检测到非空 `.SFCommunity` Cookie 后刷盘并结束登录页。
     *
     * @param url 刚刚完成加载的页面地址，用于排除无关域名页面。
     */
    private fun finishWhenSessionCookieExists(url: String) {
        if (!isSfacgHost(Uri.parse(url).host)) return
        if (sessionCookieValue() == null) return
        CookieManager.getInstance().flush()
        setResult(Activity.RESULT_OK)
        finish()
    }

    /** 读取有效的 `.SFCommunity` 值；Cookie 删除留下的空值不算已登录。 */
    private fun sessionCookieValue(): String? {
        val cookie = CookieManager.getInstance().getCookie("https://book.sfacg.com/") ?: return null
        for (part in cookie.split(";")) {
            val pair = part.trim()
            if (!pair.startsWith(".SFCommunity=")) continue
            val value = pair.removePrefix(".SFCommunity=")
            if (value.isNotEmpty()) return value
        }
        return null
    }

    /** 判断主机名是否属于 `sfacg.com` 或其子域名。 */
    private fun isSfacgHost(host: String?): Boolean {
        val normalized = host?.lowercase() ?: return false
        return normalized == "sfacg.com" || normalized.endsWith(".sfacg.com")
    }

    /** 销毁页面前先将全部 WebView 从视图树摘除，再停止加载并释放原生资源。 */
    override fun onDestroy() {
        if (::container.isInitialized) {
            container.removeAllViews()
        }
        extraWebViews.forEach {
            it.stopLoading()
            it.destroy()
        }
        extraWebViews.clear()
        if (::webView.isInitialized) {
            webView.stopLoading()
            webView.destroy()
        }
        super.onDestroy()
    }

    private companion object {
        /** SF 官方登录入口，全程由用户在官方页面完成认证。 */
        const val OFFICIAL_LOGIN_URL = "https://passport.sfacg.com/"

        /** 与 Rust 侧 `SF_WEB_USER_AGENT` 一致的桌面浏览器 UA，只作用于登录 WebView。 */
        const val DESKTOP_USER_AGENT =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"
    }
}
