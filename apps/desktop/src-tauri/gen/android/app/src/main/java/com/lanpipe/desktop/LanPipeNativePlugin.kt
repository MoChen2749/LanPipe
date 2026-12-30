package com.lanpipe.desktop

import android.app.Activity
import android.Manifest
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.Settings
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.activity.result.ActivityResult
import androidx.core.content.FileProvider
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.Locale
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import org.json.JSONObject

/**
 * LanPipe Android 原生桥接插件。
 *
 * 与 Rust 侧 `src/mobile.rs` 中的 `NativeBridge` 一一对应，命令名必须保持一致：
 * - `getInsets`      -> WindowInsets（dp），Rust 侧轮询后 emit `android:insets`
 * - `pickFiles`      -> SAF ACTION_OPEN_DOCUMENT 多选：零暂存，返回 `{items:[...]}`（直读路径或 content:// 条目）
 * - `pickFolder`     -> SAF ACTION_OPEN_DOCUMENT_TREE：零暂存，后台扫描目录树生成条目清单（不复制文件）
 * - `pickProgress`   -> 选择/扫描进度，前端轮询显示，避免大目录扫描时卡死主线程
 * - `openPath`       -> 用系统应用打开本地文件（FileProvider）
 * - `startForeground`/`stopForeground` -> dataSync 前台服务
 *
 * 说明：零暂存发送。若已授予「所有文件访问」（Android 11+）或旧版读权限，把 `primary:`/`<卷ID>:`
 * 文档映射为 /storage 真实路径直接交给 Rust；否则只返回 `content://` 条目清单（不复制、不落盘），
 * 发送时由 Rust 经 [SafBridge.openFd] 按需取只读 FD 流式读取。目录结构（含空目录）在扫描时确定。
 */
@TauriPlugin
class LanPipeNativePlugin(private val appActivity: Activity) : Plugin(appActivity) {

    companion object {
        private const val TAG = "lanpipe-native"
        private const val MAX_TREE_DEPTH = 24
        private val PROP_LINE = Regex("^\\[([^\\]]+)]:\\s*\\[(.*)]$")
    }

    /** 导入进度快照；前端每 ~250ms 轮询一次（只在后台导入期间显示）。 */
    private data class PickProgress(
        val active: Boolean,
        val phase: String,
        val files: Int,
        val totalFiles: Int,
        val bytes: Long,
        val totalBytes: Long,
        val message: String,
    )

    private data class TreeFile(
        val docId: String,
        val rel: String,
        val size: Long,
        val mtime: Long,
        val dir: Boolean = false,
    )

    private data class ChildRow(val docId: String, val name: String, val mime: String?, val size: Long, val mtime: Long)

    private class ImportStats {
        var dirs: Int = 0
        var files: Int = 0
        var totalBytes: Long = 0L
    }

    private val progressRef = AtomicReference(PickProgress(false, "", 0, 0, 0L, 0L, ""))

    /** 导入任务串行执行：避免多次选择并发写同一个导入目录，也让进度只有一个来源。 */
    private val importWorker: ExecutorService = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "lanpipe-import").apply { isDaemon = true }
    }

    private fun setProgress(progress: PickProgress) {
        progressRef.set(progress)
    }

    // ------------------------------------------------------------------
    // 日志：Rust 侧 `native_log` 转发到 logcat（tag lanpipe-native）
    // ------------------------------------------------------------------

    @Command
    fun log(invoke: Invoke) {
        val msg: String = invoke.getArgs().getString("msg") ?: ""
        if (msg.isNotEmpty()) {
            Log.i(TAG, msg)
        }
        invoke.resolve()
    }

    // ------------------------------------------------------------------
    // 禁用硬件加速：切换 WebView 图层类型（立即生效；默认开启）
    // ------------------------------------------------------------------

    @Command
    fun setHardwareAcceleration(invoke: Invoke) {
        val enabled = invoke.getArgs().optBoolean("enabled", true)
        try {
            MainActivity.setHardwareAcceleration(enabled)
            invoke.resolve()
        } catch (e: Exception) {
            Log.w(TAG, "setHardwareAcceleration failed: $e")
            invoke.reject("切换硬件加速失败: ${e.message}")
        }
    }

    // ------------------------------------------------------------------
    // WindowInsets
    // ------------------------------------------------------------------

    @Command
    fun getInsets(invoke: Invoke) {
        invoke.resolve(
            JSObject().apply {
                put("top", MainActivity.insetsTopDp)
                put("bottom", MainActivity.insetsBottomDp)
                put("ime", MainActivity.insetsImeDp)
            }
        )
    }

    // ------------------------------------------------------------------
    // 本地网络访问权限（Android 17 / API 37 的 Local Network Protection）
    // ------------------------------------------------------------------

    @Command
    fun localNetworkStatus(invoke: Invoke) {
        invoke.resolve(
            JSObject().apply {
                put("status", MainActivity.localNetworkPermission)
            }
        )
    }
    // ------------------------------------------------------------------
    // 接收目录选择：公共下载目录需要「所有文件访问」权限
    // ------------------------------------------------------------------

    @Command
    fun allFilesAccess(invoke: Invoke) {
        val sdk = Build.VERSION.SDK_INT
        // 存储能力按版本分层：
        // - API <= 28（Android 9 及以下）：WRITE_EXTERNAL_STORAGE 运行时权限 + 直接路径可写公共 Download；
        // - API 29（Android 10）：分区存储生效，直接路径写公共目录被禁止，需走 MediaStore；
        // - API >= 30：可用「所有文件访问」（MANAGE_EXTERNAL_STORAGE）直接路径写任意存储。
        val legacy = sdk <= Build.VERSION_CODES.P
        val supported = sdk >= Build.VERSION_CODES.R
        val granted = when {
            legacy -> appActivity.checkSelfPermission(
                android.Manifest.permission.WRITE_EXTERNAL_STORAGE
            ) == android.content.pm.PackageManager.PERMISSION_GRANTED
            supported -> Environment.isExternalStorageManager()
            else -> false
        }
        invoke.resolve(
            JSObject().apply {
                put("granted", granted)
                put("supported", supported)
                put("legacy", legacy)
                put("sdk", sdk)
            }
        )
    }

    @Command
    fun requestAllFilesAccess(invoke: Invoke) {
        try {
            if (Build.VERSION.SDK_INT <= Build.VERSION_CODES.P) {
                // Android 9 及以下：直接申请旧版写存储权限
                appActivity.requestPermissions(
                    arrayOf(android.Manifest.permission.WRITE_EXTERNAL_STORAGE),
                    0x4C50
                )
                invoke.resolve()
                return
            }
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                // Android 10：分区存储，没有「所有文件访问」，公共目录需走 MediaStore（暂未开放）
                invoke.resolve()
                return
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val intent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:" + appActivity.packageName)
                )
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                appActivity.startActivity(intent)
            }
            invoke.resolve()
        } catch (e: Exception) {
            Log.w(TAG, "requestAllFilesAccess failed", e)
            invoke.reject(e.message ?: "无法打开系统设置")
        }
    }

    @Command
    fun publicDownloadDir(invoke: Invoke) {
        val dir = File(
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            "LanPipe"
        )
        invoke.resolve(
            JSObject().apply {
                put("path", dir.absolutePath)
            }
        )
    }

    /**
     * 系统设备名（手机「设置 → 关于本机」里显示的名称）。
     *
     * 不同厂商存放位置不同，按优先级依次尝试：
     * 1. Settings.Global.DEVICE_NAME —— AOSP 标准位置（Android 7.1+，用户/系统可改）；
     * 2. Settings.Secure "bluetooth_name" / Settings.System "device_name" —— 部分 ROM 同步到这里；
     * 3. 厂商市场名属性：ro.product.marketname（小米 HyperOS 官方推荐）、
     *    ro.vendor.oplus.market.name（OPPO/OnePlus/realme ColorOS）、ro.oppo.market.name、
     *    ro.vivo.market.name、ro.config.marketing_name（华为 EMUI）；
     * 4. Build.MODEL 兜底。
     */
    @Command
    fun deviceName(invoke: Invoke) {
        val resolver = appActivity.contentResolver
        val candidates = linkedMapOf<String, String?>()
        candidates["settings.global.device_name"] =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N_MR1) {
                safeGet { Settings.Global.getString(resolver, Settings.Global.DEVICE_NAME) }
            } else null
        candidates["settings.secure.bluetooth_name"] =
            safeGet { Settings.Secure.getString(resolver, "bluetooth_name") }
        candidates["settings.system.device_name"] =
            safeGet { Settings.System.getString(resolver, "device_name") }
        val props = readSystemProps()
        listOf(
            "ro.product.marketname",
            "ro.product.vendor.marketname",
            "ro.product.odm.marketname",
            "ro.vendor.oplus.market.name",
            "ro.oppo.market.name",
            "ro.vivo.market.name",
            "ro.config.marketing_name",
        ).forEach { key -> candidates[key] = props[key] }
        candidates["build.model"] = Build.MODEL

        val entry = candidates.entries.firstOrNull { !it.value.isNullOrBlank() }
        val name = entry?.value?.trim().orEmpty().ifBlank { "Android" }
        Log.i(TAG, "deviceName name=$name source=${entry?.key ?: "fallback"} sdk=${Build.VERSION.SDK_INT}")
        invoke.resolve(
            JSObject().apply {
                put("name", name)
                put("source", entry?.key ?: "fallback")
                put("sdk", Build.VERSION.SDK_INT)
                put("manufacturer", Build.MANUFACTURER)
                put("model", Build.MODEL)
            },
        )
    }

    private fun safeGet(block: () -> String?): String? = try {
        block()
    } catch (e: Exception) {
        null
    }

    /** 一次性读取全部系统属性（`getprop` 输出形如 `[ro.product.model]: [Xiaomi 14]`）。 */
    private fun readSystemProps(): Map<String, String> {
        return try {
            val process = Runtime.getRuntime().exec(arrayOf("getprop"))
            val text = process.inputStream.bufferedReader().use { it.readText() }
            process.waitFor()
            text.lineSequence().mapNotNull { line ->
                val match = PROP_LINE.matchEntire(line.trim()) ?: return@mapNotNull null
                match.groupValues[1] to match.groupValues[2]
            }.toMap()
        } catch (e: Exception) {
            emptyMap()
        }
    }

    // ------------------------------------------------------------------
    // SAF：选择文件（可直读时零拷贝；否则后台流式拷入缓存 + 进度）
    // ------------------------------------------------------------------

    @Command
    fun pickFiles(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        }
        Log.i(TAG, "pickFiles: launching ACTION_OPEN_DOCUMENT")
        startActivityForResult(invoke, intent, "pickFilesResult")
    }

    @ActivityCallback
    fun pickFilesResult(invoke: Invoke, result: ActivityResult) {
        val uris = ArrayList<Uri>()
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            val clip = data.clipData
            if (clip != null) {
                for (i in 0 until clip.itemCount) uris.add(clip.getItemAt(i).uri)
            } else {
                data.data?.let { uris.add(it) }
            }
        }
        if (uris.isEmpty()) {
            Log.i(TAG, "pickFiles: cancelled")
            invoke.resolve(selectionPayload(emptyList()))
            return
        }
        runImport(invoke) { pickFilesBlocking(uris) }
    }

    /** 零暂存：直读路径直接返回；其余只返回 content:// 元数据条目（不复制文件）。 */
    private fun pickFilesBlocking(uris: List<Uri>): List<JSObject> {
        val out = ArrayList<JSObject>()
        for (uri in uris) {
            val direct = if (hasDirectStorageAccess()) directFileForUri(uri) else null
            if (direct != null && direct.isFile && direct.canRead()) {
                out.add(directSelectionItem(direct, "file"))
                continue
            }
            val rawName = queryDisplayName(uri) ?: "imported_${System.currentTimeMillis()}"
            val name = sanitizeName(rawName)
            val size = querySize(uri).coerceAtLeast(0L)
            out.add(
                selectionItem(
                    name = name,
                    kind = "file",
                    direct = false,
                    path = null,
                    entries = listOf(selectionEntry("", false, size, 0L, uri.toString())),
                )
            )
        }
        setProgress(PickProgress(false, "done", out.size, out.size, 0L, 0L, "direct"))
        return out
    }

    // ------------------------------------------------------------------
    // SAF：选择目录
    //
    // 零暂存：
    // 1) 具备共享存储直读权限时，直接返回真实目录；
    // 2) 否则在后台线程扫描目录树，返回 content:// 条目清单（文件 + 空目录），不复制文件。
    // ------------------------------------------------------------------

    @Command
    fun pickFolder(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
            )
        }
        Log.i(TAG, "pickFolder: launching ACTION_OPEN_DOCUMENT_TREE")
        startActivityForResult(invoke, intent, "pickFolderResult")
    }

    @ActivityCallback
    fun pickFolderResult(invoke: Invoke, result: ActivityResult) {
        val treeUri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || treeUri == null) {
            Log.i(TAG, "pickFolder: cancelled")
            invoke.resolve(selectionPayload(emptyList()))
            return
        }
        runImport(invoke) { pickFolderBlocking(treeUri) }
    }

    /** 前端轮询：读取当前导入进度（扫描/拷贝/校验/失败）。 */
    @Command
    fun pickProgress(invoke: Invoke) {
        val p = progressRef.get()
        invoke.resolve(
            JSObject().apply {
                put("active", p.active)
                put("phase", p.phase)
                put("files", p.files)
                put("totalFiles", p.totalFiles)
                put("bytes", p.bytes)
                put("totalBytes", p.totalBytes)
                put("message", p.message)
            }
        )
    }

    private fun pickFolderBlocking(treeUri: Uri): List<JSObject> {
        with(appActivity.contentResolver) {
            try {
                takePersistableUriPermission(treeUri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            } catch (e: Exception) {
                Log.w(TAG, "pickFolder: takePersistableUriPermission failed", e)
            }
        }
        val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
        // 1) 零拷贝直读
        if (hasDirectStorageAccess()) {
            val direct = directPathForDocId(rootDocId)
            if (direct != null && direct.isDirectory && direct.canRead() && direct.listFiles() != null) {
                Log.i(TAG, "pickFolder: direct path ${direct.absolutePath}")
                setProgress(PickProgress(false, "done", 0, 0, 0L, 0L, "direct"))
                return listOf(directSelectionItem(direct, "dir"))
            }
            Log.i(TAG, "pickFolder: direct path unavailable, scanning content tree")
        }
        val rootDocUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocId)
        val rootName = sanitizeName(queryDisplayName(rootDocUri) ?: "folder_${System.currentTimeMillis()}")
        // 2) 元数据扫描（不拷贝文件；稳定排序 → 多次导入结果一致）
        setProgress(PickProgress(true, "scan", 0, 0, 0L, 0L, ""))
        val entries = ArrayList<TreeFile>()
        val stats = ImportStats()
        collectTree(treeUri, rootDocId, "", entries, stats, 0)
        if (stats.totalBytes <= 0) {
            stats.totalBytes = entries.sumOf { it.size.coerceAtLeast(0L) }
        }
        val outEntries = ArrayList<JSObject>()
        for (e in entries) {
            if (e.dir) {
                outEntries.add(selectionEntry(e.rel, true, 0L, e.mtime, ""))
            } else {
                val uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, e.docId).toString()
                outEntries.add(selectionEntry(e.rel, false, e.size.coerceAtLeast(0L), e.mtime, uri))
            }
        }
        Log.i(TAG, "pickFolder: scan done: ${stats.files} file(s), ${stats.dirs} dir(s), ${stats.totalBytes} byte(s)")
        setProgress(PickProgress(false, "done", stats.files, stats.files, stats.totalBytes, stats.totalBytes, ""))
        return listOf(selectionItem(rootName, "dir", false, null, outEntries))
    }

    private fun collectTree(
        treeUri: Uri,
        parentDocId: String,
        relDir: String,
        out: MutableList<TreeFile>,
        stats: ImportStats,
        depth: Int,
    ) {
        if (depth > MAX_TREE_DEPTH) {
            throw IOException("文件夹层级过深（超过 $MAX_TREE_DEPTH 层）：${relDir.ifEmpty { "/" }}")
        }
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
        val rows = ArrayList<ChildRow>()
        val cursor = appActivity.contentResolver.query(childrenUri, projection, null, null, null)
            ?: throw IOException("无法读取目录：${relDir.ifEmpty { "/" }}")
        cursor.use { c ->
            while (c.moveToNext()) {
                val id = c.getString(0) ?: continue
                val name = c.getString(1) ?: "unnamed"
                val mime = c.getString(2)
                val size = if (c.isNull(3)) -1L else c.getLong(3)
                val mtime = if (c.isNull(4)) 0L else c.getLong(4)
                rows.add(ChildRow(id, name, mime, size, mtime))
            }
        }
        rows.sortWith(compareBy({ it.name.lowercase(Locale.ROOT) }, { it.name }, { it.docId }))
        val used = HashSet<String>()
        for (row in rows) {
            val safeName = uniqueName(row.name, used)
            val rel = if (relDir.isEmpty()) safeName else "$relDir/$safeName"
            if (row.mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                stats.dirs++
                out.add(TreeFile(row.docId, rel, -1L, row.mtime, dir = true))
                collectTree(treeUri, row.docId, rel, out, stats, depth + 1)
            } else {
                stats.files++
                if (row.size > 0) stats.totalBytes += row.size
                out.add(TreeFile(row.docId, rel, row.size, row.mtime))
                if (out.size % 64 == 0) {
                    setProgress(PickProgress(true, "scan", out.size, 0, 0L, stats.totalBytes, ""))
                }
            }
        }
    }

    private fun deleteRecursively(file: File) {
        if (!file.exists()) return
        if (file.isDirectory) {
            file.listFiles()?.forEach { deleteRecursively(it) }
        }
        if (!file.delete()) Log.w(TAG, "deleteRecursively: cannot delete ${file.absolutePath}")
    }

    // ------------------------------------------------------------------
    // 用系统应用打开本地文件
    // ------------------------------------------------------------------

    @Command
    fun openPath(invoke: Invoke) {
        val args = invoke.getArgs()
        val path = args.getString("path", null)
        val mode = args.getString("mode", "file") ?: "file"
        if (path.isNullOrBlank()) {
            invoke.reject("openPath: path is required")
            return
        }
        return try {
            appActivity.startActivity(viewIntentFor(path, mode == "folder"))
            Log.i(TAG, "openPath: $path ($mode)")
            invoke.resolve()
        } catch (e: Exception) {
            Log.w(TAG, "openPath failed: $path", e)
            invoke.reject(e.message ?: "无法打开该路径")
        }
    }

    private fun viewIntentFor(rawPath: String, folderMode: Boolean): Intent {
        val isContentUri = rawPath.startsWith("content://")
        val file = if (isContentUri) null else File(rawPath.removePrefix("file://"))
        val uri: Uri = if (isContentUri) {
            Uri.parse(rawPath)
        } else {
            FileProvider.getUriForFile(
                appActivity,
                "${appActivity.packageName}.fileprovider",
                file!!
            )
        }
        val mime = when {
            folderMode || (file != null && file.isDirectory) -> "resource/folder"
            isContentUri -> appActivity.contentResolver.getType(uri) ?: "*/*"
            else -> mimeOf(file!!)
        }
        return Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, mime)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    }

    private fun mimeOf(file: File): String {
        val ext = file.extension.lowercase()
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
    }

    // ------------------------------------------------------------------
    // dataSync 前台服务
    // ------------------------------------------------------------------

    @Command
    fun startForeground(invoke: Invoke) {
        return try {
            LanPipeSyncService.start(appActivity.applicationContext)
            Log.i(TAG, "startForeground: dataSync service requested")
            invoke.resolve()
        } catch (e: Exception) {
            Log.w(TAG, "startForeground failed", e)
            invoke.reject(e.message ?: "无法启动前台服务")
        }
    }

    @Command
    fun stopForeground(invoke: Invoke) {
        return try {
            LanPipeSyncService.stop(appActivity.applicationContext)
            Log.i(TAG, "stopForeground: dataSync service stopped")
            invoke.resolve()
        } catch (e: Exception) {
            Log.w(TAG, "stopForeground failed", e)
            invoke.reject(e.message ?: "无法停止前台服务")
        }
    }

    // ------------------------------------------------------------------
    // 系统分享：前端取走分享进来的 content:// URI（零暂存）
    // ------------------------------------------------------------------

    @Command
    fun takeSharedPaths(invoke: Invoke) {
        val uris = MainActivity.takeSharedUris()
        Log.i(TAG, "takeSharedPaths: ${uris.size} uri(s)")
        val items = ArrayList<JSObject>()
        for (raw in uris) {
            val uri = Uri.parse(raw)
            val direct = if (hasDirectStorageAccess()) directFileForUri(uri) else null
            if (direct != null && direct.isFile && direct.canRead()) {
                items.add(directSelectionItem(direct, "file"))
                continue
            }
            val name = sanitizeName(queryDisplayName(uri) ?: "shared_${System.currentTimeMillis()}")
            val size = querySize(uri).coerceAtLeast(0L)
            items.add(
                selectionItem(
                    name = name,
                    kind = "file",
                    direct = false,
                    path = null,
                    entries = listOf(selectionEntry("", false, size, 0L, uri.toString())),
                )
            )
        }
        invoke.resolve(selectionPayload(items))
    }

    // ------------------------------------------------------------------
    // 导出到用户目录：下载（MediaStore / 旧版直接路径）与 SAF 自选目录
    // ------------------------------------------------------------------

    private fun treePrefs() = appActivity.getSharedPreferences("lanpipe", Activity.MODE_PRIVATE)

    /** 使用 SAF 选择接收导出的目标文件夹，并持久化授权。 */
    @Command
    fun pickReceiveTree(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
            )
        }
        Log.i(TAG, "pickReceiveTree: launching ACTION_OPEN_DOCUMENT_TREE")
        startActivityForResult(invoke, intent, "pickReceiveTreeResult")
    }

    @ActivityCallback
    fun pickReceiveTreeResult(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            Log.i(TAG, "pickReceiveTree: cancelled")
            invoke.resolve(JSObject().apply { put("uri", "") })
            return
        }
        try {
            appActivity.contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            )
        } catch (e: Exception) {
            Log.w(TAG, "pickReceiveTree: persist failed", e)
        }
        treePrefs().edit().putString("receive_tree_uri", uri.toString()).apply()
        invoke.resolve(JSObject().apply { put("uri", uri.toString()) })
    }

    /** 导出已接收的目录：mode = downloads（公共下载）| legacy（旧版直接路径）| tree（SAF 目录）。 */
    @Command
    fun exportReceived(invoke: Invoke) {
        val args = invoke.getArgs()
        val src = args.getString("src", null)
        val mode = args.getString("mode", "downloads") ?: "downloads"
        val treeUri = args.getString("treeUri", null)
            ?: treePrefs().getString("receive_tree_uri", null)
        val filesJson = args.optJSONArray("files")
        val files = buildList {
            if (filesJson != null) {
                for (i in 0 until filesJson.length()) {
                    val rel = filesJson.optString(i, "")
                    if (rel.isNotBlank()) add(rel)
                }
            }
        }
        if (src.isNullOrBlank()) {
            invoke.reject("exportReceived: src is required")
            return
        }
        val root = File(src)
        if (!root.isDirectory) {
            invoke.reject("exportReceived: source directory not found")
            return
        }
        Thread {
            try {
                val counter = Counter()
                val useFiles = files.isNotEmpty()
                val destLabel = when (mode) {
                    "tree" -> {
                        val uriStr = treeUri ?: throw IllegalStateException("尚未选择目标文件夹")
                        val tree = Uri.parse(uriStr)
                        if (useFiles) copyFilesToTree(root, files, tree, counter)
                        else copyTreeToTree(root, tree, counter)
                        "所选文件夹"
                    }
                    "legacy" -> if (useFiles) {
                        copyFilesToLegacy(root, files, counter).absolutePath
                    } else {
                        copyTreeToLegacy(root, counter).absolutePath
                    }
                    else -> {
                        if (useFiles) copyFilesToMediaStore(root, files, counter)
                        else copyTreeToMediaStore(root, counter)
                        "Download/LanPipe"
                    }
                }
                val result = JSObject().apply {
                    put("files", counter.files)
                    put("bytes", counter.bytes)
                    put("dest", destLabel)
                }
                appActivity.runOnUiThread { invoke.resolve(result) }
            } catch (e: Exception) {
                Log.w(TAG, "exportReceived failed", e)
                appActivity.runOnUiThread { invoke.reject(e.message ?: "导出失败") }
            }
        }.start()
    }

    private class Counter {
        var files = 0
        var bytes = 0L
    }

    private fun copyStream(input: java.io.InputStream, output: java.io.OutputStream): Long {
        val buf = ByteArray(256 * 1024)
        var total = 0L
        while (true) {
            val n = input.read(buf)
            if (n <= 0) break
            output.write(buf, 0, n)
            total += n
        }
        return total
    }

    private fun mimeOf(name: String): String {
        val ext = name.substringAfterLast('.', "").lowercase()
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
    }

    /** 只导出指定相对路径的文件到 MediaStore「下载」（Android 10+，无需权限）。 */
    private fun copyFilesToMediaStore(root: File, files: List<String>, counter: Counter) {
        val resolver = appActivity.contentResolver
        for (raw in files) {
            val rel = raw.replace('\\', '/').trimStart('/')
            val source = File(root, rel)
            if (!source.isFile) continue
            val dir = rel.substringBeforeLast('/', "")
            val relativePath = if (dir.isEmpty()) {
                "Download/LanPipe/"
            } else {
                "Download/LanPipe/$dir/"
            }
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, source.name)
                put(MediaStore.Downloads.MIME_TYPE, mimeOf(source.name))
                put(MediaStore.Downloads.RELATIVE_PATH, relativePath)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                ?: throw IOException("无法创建下载项目：${source.name}")
            try {
                source.inputStream().use { input ->
                    resolver.openOutputStream(uri)?.use { output ->
                        counter.bytes += copyStream(input, output)
                    } ?: throw IOException("无法写入：${source.name}")
                }
                val done = ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }
                resolver.update(uri, done, null, null)
                counter.files++
            } catch (e: Exception) {
                runCatching { resolver.delete(uri, null, null) }
                throw e
            }
        }
    }

    /** 只导出指定相对路径的文件到公共下载目录（Android 9 及以下 + 旧版权限）。 */
    private fun copyFilesToLegacy(root: File, files: List<String>, counter: Counter): File {
        val base = File(
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            "LanPipe"
        )
        for (raw in files) {
            val rel = raw.replace('\\', '/').trimStart('/')
            val source = File(root, rel)
            if (!source.isFile) continue
            val target = File(base, rel)
            target.parentFile?.mkdirs()
            source.inputStream().use { input ->
                FileOutputStream(target).use { output ->
                    counter.bytes += copyStream(input, output)
                }
            }
            counter.files++
        }
        return base
    }

    /** 只导出指定相对路径的文件到 SAF 目录树（保持子目录结构）。 */
    private fun copyFilesToTree(root: File, files: List<String>, treeUri: Uri, counter: Counter) {
        val resolver = appActivity.contentResolver
        val treeDocId = DocumentsContract.getTreeDocumentId(treeUri)
        val rootDocUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, treeDocId)
        val dirCache = mutableMapOf<String, Uri>()

        fun ensureDir(relDir: String): Uri {
            if (relDir.isEmpty()) return rootDocUri
            dirCache[relDir]?.let { return it }
            val parent = ensureDir(relDir.substringBeforeLast('/', ""))
            val name = relDir.substringAfterLast('/')
            val uri = findChild(resolver, parent, name)
                ?: DocumentsContract.createDocument(
                    resolver, parent, DocumentsContract.Document.MIME_TYPE_DIR, name
                ) ?: throw IOException("无法创建目录：$name")
            dirCache[relDir] = uri
            return uri
        }

        for (raw in files) {
            val rel = raw.replace('\\', '/').trimStart('/')
            val source = File(root, rel)
            if (!source.isFile) continue
            val dir = rel.substringBeforeLast('/', "")
            val parent = ensureDir(dir)
            val existing = findChild(resolver, parent, source.name)
            val docUri = existing ?: DocumentsContract.createDocument(
                resolver, parent, mimeOf(source.name), source.name
            ) ?: throw IOException("无法创建文件：${source.name}")
            source.inputStream().use { input ->
                resolver.openOutputStream(docUri, "wt")?.use { output ->
                    counter.bytes += copyStream(input, output)
                } ?: throw IOException("无法写入：${source.name}")
            }
            counter.files++
        }
    }

    /** 在 SAF 目录下按显示名查找已存在的子项。 */
    private fun findChild(resolver: android.content.ContentResolver, parent: Uri, name: String): Uri? {
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(
            parent, DocumentsContract.getDocumentId(parent)
        )
        resolver.query(
            childrenUri,
            arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME),
            null, null, null
        )?.use { cursor ->
            while (cursor.moveToNext()) {
                if (cursor.getString(1) == name) {
                    return DocumentsContract.buildDocumentUriUsingTree(parent, cursor.getString(0))
                }
            }
        }
        return null
    }
    /** 递归写入 MediaStore 的「下载」集合（Android 10+ 无需任何权限）。 */
    private fun copyTreeToMediaStore(root: File, counter: Counter) {
        val baseName = root.name.ifBlank { "LanPipe" }
        fun walk(dir: File, rel: String) {
            for (child in dir.listFiles() ?: return) {
                if (child.isDirectory) {
                    walk(child, if (rel.isEmpty()) child.name else "$rel/${child.name}")
                    continue
                }
                val relativePath = buildString {
                    append("Download/LanPipe/")
                    append(baseName)
                    if (rel.isNotEmpty()) { append('/'); append(rel) }
                }
                val values = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, child.name)
                    put(MediaStore.Downloads.MIME_TYPE, mimeOf(child.name))
                    put(MediaStore.Downloads.RELATIVE_PATH, relativePath)
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val resolver = appActivity.contentResolver
                val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: throw IOException("无法创建下载项目：${child.name}")
                try {
                    child.inputStream().use { input ->
                        resolver.openOutputStream(uri)?.use { output ->
                            counter.bytes += copyStream(input, output)
                        } ?: throw IOException("无法写入：${child.name}")
                    }
                    val done = ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }
                    resolver.update(uri, done, null, null)
                    counter.files++
                } catch (e: Exception) {
                    runCatching { resolver.delete(uri, null, null) }
                    throw e
                }
            }
        }
        walk(root, "")
    }

    /** Android 9 及以下：旧版权限 + 直接路径写入 Download/LanPipe。 */
    private fun copyTreeToLegacy(root: File, counter: Counter): File {
        val destRoot = File(
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            "LanPipe/${root.name.ifBlank { "LanPipe" }}"
        )
        fun walk(dir: File, out: File) {
            out.mkdirs()
            for (child in dir.listFiles() ?: return) {
                val target = File(out, child.name)
                if (child.isDirectory) {
                    walk(child, target)
                } else {
                    child.inputStream().use { input ->
                        FileOutputStream(target).use { output ->
                            counter.bytes += copyStream(input, output)
                        }
                    }
                    counter.files++
                }
            }
        }
        walk(root, destRoot)
        return destRoot
    }

    /** 任意版本：通过 SAF 目录树写入用户所选文件夹。 */
    private fun copyTreeToTree(root: File, treeUri: Uri, counter: Counter) {
        val resolver = appActivity.contentResolver
        val treeDocId = DocumentsContract.getTreeDocumentId(treeUri)
        val rootDocUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, treeDocId)
        val baseName = root.name.ifBlank { "LanPipe" }
        val targetDirUri = DocumentsContract.createDocument(
            resolver, rootDocUri, DocumentsContract.Document.MIME_TYPE_DIR, baseName
        ) ?: throw IOException("无法创建目录：$baseName")
        fun walk(dir: File, parentDocUri: Uri) {
            for (child in dir.listFiles() ?: return) {
                if (child.isDirectory) {
                    val subUri = DocumentsContract.createDocument(
                        resolver, parentDocUri, DocumentsContract.Document.MIME_TYPE_DIR, child.name
                    ) ?: throw IOException("无法创建目录：${child.name}")
                    walk(child, subUri)
                    continue
                }
                val docUri = DocumentsContract.createDocument(
                    resolver, parentDocUri, mimeOf(child.name), child.name
                ) ?: throw IOException("无法创建文件：${child.name}")
                child.inputStream().use { input ->
                    resolver.openOutputStream(docUri)?.use { output ->
                        counter.bytes += copyStream(input, output)
                    } ?: throw IOException("无法写入：${child.name}")
                }
                counter.files++
            }
        }
        walk(root, targetDirUri)
    }
    // ------------------------------------------------------------------
    // 工具方法
    // ------------------------------------------------------------------

    private fun selectionPayload(items: List<JSObject>): JSObject {
        val array = JSArray()
        for (item in items) array.put(item)
        return JSObject().put("items", array)
    }

    private fun selectionItem(
        name: String,
        kind: String,
        direct: Boolean,
        path: String?,
        entries: List<JSObject>,
    ): JSObject {
        val entryArray = JSArray()
        for (entry in entries) entryArray.put(entry)
        return JSObject().apply {
            put("name", name)
            put("kind", kind)
            put("direct", direct)
            put("path", path ?: JSONObject.NULL)
            put("entries", entryArray)
        }
    }

    private fun selectionEntry(rel: String, dir: Boolean, size: Long, mtime: Long, uri: String): JSObject =
        JSObject().apply {
            put("rel", rel)
            put("dir", dir)
            put("size", size)
            put("mtime", mtime)
            put("uri", uri)
        }

    private fun directSelectionItem(file: File, kind: String): JSObject =
        selectionItem(name = file.name, kind = kind, direct = true, path = file.absolutePath, entries = emptyList())

    /** 在单线程后台队列执行选择/扫描：完成后回到主线程 resolve/reject，避免阻塞 Activity 回调线程。 */
    private fun runImport(invoke: Invoke, work: () -> List<JSObject>) {
        importWorker.execute {
            cleanupStaleImportTemps()
            try {
                val items = work()
                Log.i(TAG, "import: done (${items.size} item(s))")
                appActivity.runOnUiThread { invoke.resolve(selectionPayload(items)) }
            } catch (e: Exception) {
                Log.w(TAG, "import: failed", e)
                val msg = friendlyImportError(e)
                setProgress(PickProgress(false, "error", 0, 0, 0L, 0L, msg))
                appActivity.runOnUiThread { invoke.reject(msg) }
            }
        }
    }

    /** 清理旧版本拷贝导入留下的目录（零暂存后不再生成，仅回收历史残留）。 */
    private fun cleanupStaleImportTemps() {
        try {
            for (dir in listOf(File(appActivity.filesDir, "imports"), File(appActivity.cacheDir, "imports"))) {
                if (dir.exists()) {
                    Log.i(TAG, "cleanupStaleImportTemps: remove legacy ${dir.absolutePath}")
                    deleteRecursively(dir)
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "cleanupStaleImportTemps failed", e)
        }
    }

    private fun friendlyImportError(e: Throwable): String {
        val raw = e.message ?: e.javaClass.simpleName
        return when {
            raw.contains("ENOSPC", ignoreCase = true) || raw.contains("No space left", ignoreCase = true) ->
                "存储空间不足，无法完成导入：$raw"
            else -> raw
        }
    }

    // ------------------------------------------------------------------
    // 共享存储直读（零拷贝）：用真实 /storage 路径替换 SAF 拷贝
    // ------------------------------------------------------------------

    /**
     * 是否可以直接按 /storage 真实路径读共享存储：
     * - Android 11+：需要「所有文件访问」授权（MANAGE_EXTERNAL_STORAGE）；
     * - Android 9 及以下：READ_EXTERNAL_STORAGE 即可；
     * - Android 10：分区存储下不走直读，退回 SAF 流拷贝。
     */
    private fun hasDirectStorageAccess(): Boolean {
        val sdk = Build.VERSION.SDK_INT
        return when {
            sdk >= Build.VERSION_CODES.R -> Environment.isExternalStorageManager()
            sdk <= Build.VERSION_CODES.P -> appActivity.checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
            else -> false
        }
    }

    /** 把 SAF 文档/目录树 URI 的 documentId（如 `primary:Download/foo`）映射到真实文件。 */
    private fun directFileForUri(uri: Uri): File? {
        val docId = try {
            DocumentsContract.getDocumentId(uri)
        } catch (e: Exception) {
            null
        } ?: return null
        return directPathForDocId(docId)
    }

    private fun directPathForDocId(docId: String): File? {
        val sep = docId.indexOf(':')
        if (sep <= 0) return null
        val volume = docId.substring(0, sep)
        val rel = docId.substring(sep + 1).trimStart('/')
        val root = when {
            volume.equals("primary", ignoreCase = true) -> Environment.getExternalStorageDirectory()
            volume.isBlank() -> return null
            else -> File("/storage", volume)
        }
        if (!root.isDirectory) return null
        val file = if (rel.isEmpty()) root else File(root, rel)
        return try {
            val canonicalRoot = root.canonicalFile
            val canonical = file.canonicalFile
            val rootPath = canonicalRoot.path.trimEnd(File.separatorChar)
            if (canonical.path == rootPath || canonical.path.startsWith(rootPath + File.separator)) canonical else null
        } catch (e: Exception) {
            null
        }
    }

    // ------------------------------------------------------------------
    // 导入名称/清单/哈希工具
    // ------------------------------------------------------------------

    /** 同一目录下按「小写名 → 原名 → docId」去重，输出确定性的安全文件名。 */
    private fun uniqueName(rawName: String, used: MutableSet<String>): String {
        val base = sanitizeName(rawName)
        var candidate = base
        var index = 2
        while (!used.add(candidate.lowercase(Locale.ROOT))) {
            candidate = withSuffix(base, index)
            index++
        }
        return candidate
    }

    /** 冲突改名：`name (2).ext` / `name (2)`。 */
    private fun withSuffix(name: String, index: Int): String {
        val dot = name.lastIndexOf('.')
        return if (dot > 0 && dot < name.length - 1 && name.length - dot <= 12) {
            name.substring(0, dot) + " ($index)" + name.substring(dot)
        } else {
            "$name ($index)"
        }
    }

    private fun querySize(uri: Uri): Long {
        return try {
            appActivity.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (index >= 0 && !cursor.isNull(index)) cursor.getLong(index) else -1L
                } else {
                    -1L
                }
            } ?: -1L
        } catch (e: Exception) {
            Log.w(TAG, "querySize failed for $uri", e)
            -1L
        }
    }

    private fun queryDisplayName(uri: Uri): String? {
        return try {
            appActivity.contentResolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME),
                null,
                null,
                null
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (index >= 0) cursor.getString(index) else null
                } else {
                    null
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "queryDisplayName failed for $uri", e)
            null
        }
    }

    private fun sanitizeName(name: String): String {
        val cleaned = name.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001F]"), "_").trim()
        val base = if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") "unnamed" else cleaned
        // 按 UTF-8 字节截断到 180 字节：原实现按 120 个字符截断，中文名可达 360 字节，
        // 在 ext4/媒体存储（255 字节上限）上会创建文件失败。
        val sb = StringBuilder()
        var bytes = 0
        for (ch in base) {
            val b = ch.toString().toByteArray(Charsets.UTF_8).size
            if (bytes + b > 180) break
            sb.append(ch)
            bytes += b
        }
        return sb.toString().ifEmpty { "unnamed" }
    }
}
