package com.lanpipe.desktop

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.net.wifi.WifiManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.roundToInt

/**
 * LanPipe Android 主 Activity。
 *
 * 在生成的 `TauriActivity` 基础上补齐 Android 平台能力：
 * - edge-to-edge + WindowInsets 采集（Rust 侧轮询后 emit `android:insets`）；
 * - 返回键：优先派发前端监听的 `android:back` DOM 事件（Android 13+ 走 OnBackPressedDispatcher，
 *   低版本同样由 dispatcher 兜底，无需区分实现）；
 * - 前台 WifiManager.MulticastLock：onResume 获取 / onPause 释放，用于局域网 UDP 多播发现；
 * - Android 13+ 动态申请 POST_NOTIFICATIONS（前台服务通知需要）。
 *
 * 其余能力（SAF、前台服务、insets 读取）在 [LanPipeNativePlugin] 中实现。
 */
class MainActivity : TauriActivity() {

    companion object {
        private const val TAG = "lanpipe-native"
        private const val MULTICAST_LOCK_TAG = "lanpipe-multicast"

        /**
         * Android 17（API 37）起，访问局域网需要运行时权限 `ACCESS_LOCAL_NETWORK`；
         * 未授权时内核对本 UID 的局域网收发包直接返回 EPERM。
         *
         * 取值：`granted` / `denied` / `not_required`（API < 36）/ `unknown`。
         */
        private const val PERM_LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"
        private const val LOCAL_NETWORK_MIN_SDK = 36

        @Volatile
        var localNetworkPermission: String = "unknown"
            private set

        /**
         * 系统分享进来的文件已拷到缓存后的本地绝对路径，等前端取走（取走后清空）。
         */
        private val pendingShared = ArrayList<String>()

        fun takeSharedPaths(): List<String> {
            synchronized(pendingShared) {
                if (pendingShared.isEmpty()) return emptyList()
                val copy = ArrayList(pendingShared)
                pendingShared.clear()
                return copy
            }
        }
        /** 供 LanPipeNativePlugin#getInsets 读取，单位 dp。 */
        @Volatile
        var insetsTopDp: Int = 0
            private set
        @Volatile
        var insetsBottomDp: Int = 0
            private set
        @Volatile
        var insetsImeDp: Int = 0
            private set

        /** WebView 引用，供设置项「禁用硬件加速」切换图层类型。 */
        @Volatile
        private var webViewRef: WebView? = null

        /** 硬件加速开关（默认开启）；`setLayerType` 立即生效，重启后由前端按配置重新应用。 */
        @Volatile
        var hardwareAccelerationEnabled: Boolean = true
            private set

        fun setHardwareAcceleration(enabled: Boolean) {
            hardwareAccelerationEnabled = enabled
            val view = webViewRef
            if (view != null) {
                view.post { applyWebViewLayer(view, enabled) }
            }
            Log.i(TAG, "hardware acceleration " + if (enabled) "enabled" else "disabled")
        }

        private fun applyWebViewLayer(view: WebView, enabled: Boolean) {
            // LAYER_TYPE_SOFTWARE 强制软件绘制；改回 LAYER_TYPE_NONE 恢复系统默认（硬件加速）。
            view.setLayerType(
                if (enabled) View.LAYER_TYPE_NONE else View.LAYER_TYPE_SOFTWARE,
                null
            )
        }
    }

    private var webView: WebView? = null
    private var multicastLock: WifiManager.MulticastLock? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        // 局域网点对点：把本进程的默认网络固定到 Wi-Fi，避免手机开着 VPN/代理（tun 接口）
        // 时把局域网广播与直连 TCP 都路由进 VPN 隧道，导致「发现不到设备、直连也失败」。
        bindToWifiNetwork()
        watchWifiNetwork()
        refreshLocalNetworkPermission()
        requestLocalNetworkPermissionIfNeeded()
        requestReadStorageIfNeeded()

        // 冷启动由系统分享拉起时，先把文件拷进缓存，等前端取走。
        handleShareIntent(intent)
        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    val view = webView
                    if (view == null) {
                        // WebView 尚未就绪：退到后台，避免返回键完全失效。
                        Log.w(TAG, "back pressed before webview ready; moving task to back")
                        moveTaskToBack(true)
                        return
                    }
                    // 前端 src/main.ts 监听 window 上的 "android:back" 事件并执行 history.back()。
                    view.evaluateJavascript(
                        "window.dispatchEvent(new CustomEvent('android:back'))",
                        null
                    )
                }
            }
        )

        requestNotificationPermissionIfNeeded()
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        this.webView = webView
        webViewRef = webView
        if (!hardwareAccelerationEnabled) {
            applyWebViewLayer(webView, false)
        }
        val root = findViewById<View>(android.R.id.content) ?: webView
        ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            val density = resources.displayMetrics.density.coerceAtLeast(0.1f)
            insetsTopDp = (bars.top / density).roundToInt()
            insetsBottomDp = (bars.bottom / density).roundToInt()
            insetsImeDp = (ime.bottom / density).roundToInt()
            insets
        }
        ViewCompat.requestApplyInsets(root)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleShareIntent(intent)
    }

    /**
     * 处理系统分享：ACTION_SEND（单文件）/ ACTION_SEND_MULTIPLE（多文件）。
     *
     * 分享 URI 是 content://，Rust/前端的 std::fs 读不了；先拷到
     * cacheDir/imports/shared-<ts>/，把绝对路径塞进待发送队列。
     */
    private fun handleShareIntent(intent: Intent?) {
        if (intent == null) return
        val action = intent.action
        if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return
        val uris = ArrayList<Uri>()
        if (action == Intent.ACTION_SEND) {
            @Suppress("DEPRECATION")
            (intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))?.let { uris.add(it) }
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)?.let { uris.addAll(it) }
        }
        if (uris.isEmpty()) {
            Log.w(TAG, "share intent without EXTRA_STREAM, action=$action")
            return
        }
        val destDir = java.io.File(java.io.File(cacheDir, "imports"), "shared-${System.currentTimeMillis()}")
        if (!destDir.exists() && !destDir.mkdirs()) {
            Log.w(TAG, "share intent: cannot create ${destDir.absolutePath}")
            return
        }
        val copied = ArrayList<String>()
        uris.forEachIndexed { index, uri ->
            try {
                val name = queryShareName(uri) ?: "shared-$index"
                val safe = name.replace(Regex("[\\\\/:*?\"<>|]"), "_")
                val target = java.io.File(destDir, safe)
                contentResolver.openInputStream(uri)?.use { input ->
                    target.outputStream().use { output -> input.copyTo(output) }
                }
                if (target.exists()) copied.add(target.absolutePath)
            } catch (e: Exception) {
                Log.w(TAG, "share intent: copy failed for $uri", e)
            }
        }
        if (copied.isEmpty()) return
        synchronized(pendingShared) { pendingShared.addAll(copied) }
        Log.i(TAG, "share intent: staged ${copied.size}/${uris.size} file(s) in ${destDir.absolutePath}")
    }

    private fun queryShareName(uri: Uri): String? {
        return try {
            contentResolver.query(
                uri,
                arrayOf(android.provider.OpenableColumns.DISPLAY_NAME),
                null,
                null,
                null
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(android.provider.OpenableColumns.DISPLAY_NAME)
                    if (index >= 0) cursor.getString(index) else null
                } else null
            }
        } catch (e: Exception) {
            Log.w(TAG, "share intent: query name failed", e)
            null
        }
    }
    override fun onResume() {
        super.onResume()
        refreshLocalNetworkPermission()
        acquireMulticastLock()
    }

    override fun onPause() {
        releaseMulticastLock()
        super.onPause()
    }

    override fun onDestroy() {
        releaseMulticastLock()
        webViewRef = null
        webView = null
        super.onDestroy()
    }

    private fun acquireMulticastLock() {
        if (multicastLock?.isHeld == true) return
        try {
            val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            if (wifi == null) {
                Log.w(TAG, "multicast lock: WifiManager unavailable")
                return
            }
            val lock = multicastLock ?: wifi.createMulticastLock(MULTICAST_LOCK_TAG).also {
                it.setReferenceCounted(false)
            }
            lock.acquire()
            multicastLock = lock
            Log.i(TAG, "multicast lock acquired")
        } catch (e: Exception) {
            Log.w(TAG, "multicast lock acquire failed", e)
        }
    }

    private fun releaseMulticastLock() {
        try {
            val lock = multicastLock
            if (lock != null && lock.isHeld) {
                lock.release()
                Log.i(TAG, "multicast lock released")
            }
        } catch (e: Exception) {
            Log.w(TAG, "multicast lock release failed", e)
        }
    }

    /**
     * 刷新「本地网络访问」权限状态。
     *
     * Android 17 的 Local Network Protection 要求应用持有 `ACCESS_LOCAL_NETWORK`
     * 才能收发局域网报文；`pm grant`/`appops set` 对该权限不生效，必须走运行时授权弹窗。
     */
    private fun refreshLocalNetworkPermission() {
        if (Build.VERSION.SDK_INT < LOCAL_NETWORK_MIN_SDK) {
            localNetworkPermission = "not_required"
            return
        }
        val granted = ContextCompat.checkSelfPermission(this, PERM_LOCAL_NETWORK) ==
            PackageManager.PERMISSION_GRANTED
        localNetworkPermission = if (granted == true) "granted" else "denied"
        Log.i(TAG, "ACCESS_LOCAL_NETWORK=$localNetworkPermission sdk=${Build.VERSION.SDK_INT}")
    }

    /**
     * Android 12 及以下需要一个「读文件」运行时权限，选择文件/读取用户目录里的内容才不会被
     * 系统或厂商 ROM 直接拒绝。Android 13+ 由 SAF 选择器按需授权，无需该权限。
     */
    private fun requestReadStorageIfNeeded() {
        if (Build.VERSION.SDK_INT > Build.VERSION_CODES.S_V2) return
        val perm = "android.permission.READ_EXTERNAL_STORAGE"
        if (ContextCompat.checkSelfPermission(this, perm) == PackageManager.PERMISSION_GRANTED) return
        try {
            requestPermissions(arrayOf(perm), 0x4C51)
            Log.i(TAG, "READ_EXTERNAL_STORAGE requested sdk=${Build.VERSION.SDK_INT}")
        } catch (err: Throwable) {
            Log.w(TAG, "READ_EXTERNAL_STORAGE request failed: $err")
        }
    }

    private fun requestLocalNetworkPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT < LOCAL_NETWORK_MIN_SDK) return
        if (localNetworkPermission == "granted") return
        try {
            requestPermissions(arrayOf(PERM_LOCAL_NETWORK)) { granted ->
                localNetworkPermission = if (granted == true) "granted" else "denied"
                Log.i(TAG, "ACCESS_LOCAL_NETWORK request result=$localNetworkPermission")
            }
        } catch (e: Exception) {
            Log.w(TAG, "ACCESS_LOCAL_NETWORK request failed", e)
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val granted = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.POST_NOTIFICATIONS
        ) == PackageManager.PERMISSION_GRANTED
        if (granted) return
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS)) { result ->
            Log.i(TAG, "POST_NOTIFICATIONS granted=$result")
        }
    }

    /**
     * 把进程默认网络绑定到 Wi-Fi（若当前有 Wi-Fi 网络）。
     *
     * Android 的 VPN/代理应用会把进程里的 socket 路由进 tun 接口，局域网工具在这种环境下
     * 既收不到广播、也连不通同网段设备。这里只做「选择已有的 Wi-Fi 网络并绑定」，
     * 不主动请求新网络，避免影响用户网络选择。
     */
    private fun bindToWifiNetwork() {
        try {
            val cm = applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return
            val wifi = cm.allNetworks.firstOrNull { network ->
                val caps = cm.getNetworkCapabilities(network) ?: return@firstOrNull false
                caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
                    !caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
            }
            if (wifi == null) {
                Log.w(TAG, "bindProcessToNetwork: 当前没有 Wi-Fi 网络")
                return
            }
            bindProcessToNetwork(wifi)
        } catch (e: Exception) {
            Log.w(TAG, "bindProcessToNetwork failed", e)
        }
    }

    /**
     * 监听 Wi-Fi 网络上下线。
     *
     * App 启动时 Wi-Fi 可能还没连上（或启动后才切换网络），只绑一次会一直用错网络：
     * 进程继续走 VPN/蜂窝，局域网发现与直连都会失败。这里在 Wi-Fi 可用时重新绑定。
     */
    private fun watchWifiNetwork() {
        try {
            val cm = applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return
            val request = NetworkRequest.Builder()
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .build()
            cm.registerNetworkCallback(request, object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    bindProcessToNetwork(network)
                }

                override fun onLost(network: Network) {
                    Log.w(TAG, "wifi lost: $network")
                }
            })
            Log.i(TAG, "wifi network callback registered")
        } catch (e: Exception) {
            Log.w(TAG, "registerNetworkCallback failed", e)
        }
    }

    private fun bindProcessToNetwork(network: Network) {
        try {
            val cm = applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return
            val caps = cm.getNetworkCapabilities(network)
            if (caps == null ||
                !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
            ) {
                Log.w(TAG, "bindProcessToNetwork: 目标网络不是 Wi-Fi")
                return
            }
            val bound = cm.bindProcessToNetwork(network)
            Log.i(TAG, "bindProcessToNetwork(wifi=$network) = $bound")
        } catch (e: Exception) {
            Log.w(TAG, "bindProcessToNetwork failed", e)
        }
    }
}
