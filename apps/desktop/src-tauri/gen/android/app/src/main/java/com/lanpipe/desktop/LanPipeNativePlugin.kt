package com.lanpipe.desktop

import android.app.Activity
import android.content.ContentValues
import android.content.Intent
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

/**
 * LanPipe Android 原生桥接插件。
 *
 * 与 Rust 侧 `src/mobile.rs` 中的 `NativeBridge` 一一对应，命令名必须保持一致：
 * - `getInsets`      -> WindowInsets（dp），Rust 侧轮询后 emit `android:insets`
 * - `pickFiles`      -> SAF ACTION_OPEN_DOCUMENT 多选，拷贝到 cacheDir/imports/<ts>/
 * - `pickFolder`     -> SAF ACTION_OPEN_DOCUMENT_TREE，整棵目录树拷贝到缓存后返回本地路径
 * - `openPath`       -> 用系统应用打开本地文件（FileProvider）
 * - `startForeground`/`stopForeground` -> dataSync 前台服务
 *
 * 说明：SAF 返回的是 `content://` URI，WebView/网络层无法直接读取，因此必须先拷贝到应用私有缓存，
 * 再把绝对路径交给 Rust/前端；拷贝是同步的，在 Activity 回调线程上执行。
 */
@TauriPlugin
class LanPipeNativePlugin(private val appActivity: Activity) : Plugin(appActivity) {

    companion object {
        private const val TAG = "lanpipe-native"
        private const val MAX_TREE_DEPTH = 24
        private val PROP_LINE = Regex("^\\[([^\\]]+)]:\\s*\\[(.*)]$")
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
    // SAF：选择文件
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
        if (result.resultCode != Activity.RESULT_OK) {
            Log.i(TAG, "pickFiles: cancelled")
            invoke.resolve(pathsPayload(emptyList()))
            return
        }
        val data = result.data
        val uris = ArrayList<Uri>()
        val clip = data?.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) uris.add(clip.getItemAt(i).uri)
        } else {
            data?.data?.let { uris.add(it) }
        }
        val destDir = newImportDir()
        val out = ArrayList<String>()
        for (uri in uris) {
            try {
                out.add(copyUriToFile(uri, destDir, null).absolutePath)
            } catch (e: Exception) {
                Log.w(TAG, "pickFiles: copy failed for $uri", e)
            }
        }
        Log.i(TAG, "pickFiles: copied ${out.size}/${uris.size} file(s) into ${destDir.absolutePath}")
        invoke.resolve(pathsPayload(out))
    }

    // ------------------------------------------------------------------
    // SAF：选择目录（递归拷贝）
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
            invoke.resolve(pathsPayload(emptyList()))
            return
        }
        try {
            appActivity.contentResolver.takePersistableUriPermission(
                treeUri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION
            )
        } catch (e: Exception) {
            Log.w(TAG, "pickFolder: takePersistableUriPermission failed", e)
        }
        return try {
            val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
            val rootName = queryDisplayName(DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocId))
                ?: "folder_${System.currentTimeMillis()}"
            val destDir = File(newImportDir(), sanitizeName(rootName)).apply { mkdirs() }
            val copied = walkTree(treeUri, rootDocId, destDir, 0)
            Log.i(TAG, "pickFolder: copied $copied file(s) into ${destDir.absolutePath}")
            invoke.resolve(pathsPayload(listOf(destDir.absolutePath)))
        } catch (e: Exception) {
            Log.w(TAG, "pickFolder: failed", e)
            invoke.reject(e.message ?: "无法读取所选目录")
        }
    }

    private fun walkTree(treeUri: Uri, parentDocId: String, destDir: File, depth: Int): Int {
        if (depth > MAX_TREE_DEPTH) {
            Log.w(TAG, "walkTree: max depth reached at $parentDocId")
            return 0
        }
        var copied = 0
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE
        )
        appActivity.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
            while (cursor.moveToNext()) {
                val childId = cursor.getString(0) ?: continue
                val name = cursor.getString(1) ?: "unnamed"
                val mime = cursor.getString(2)
                val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, childId)
                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                    val subDir = File(destDir, sanitizeName(name)).apply { mkdirs() }
                    copied += walkTree(treeUri, childId, subDir, depth + 1)
                } else {
                    try {
                        copyUriToFile(docUri, destDir, name)
                        copied++
                    } catch (e: Exception) {
                        Log.w(TAG, "walkTree: copy failed for $docUri", e)
                    }
                }
            }
        }
        return copied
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
    // 系统分享：前端取走已暂存的文件路径
    // ------------------------------------------------------------------

    @Command
    fun takeSharedPaths(invoke: Invoke) {
        val paths = MainActivity.takeSharedPaths()
        Log.i(TAG, "takeSharedPaths: ${paths.size} file(s)")
        invoke.resolve(pathsPayload(paths))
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

    private fun pathsPayload(paths: List<String>): JSObject {
        val array = JSArray()
        for (path in paths) array.put(path)
        return JSObject().put("paths", array)
    }

    /** 每次选取生成独立的导入目录：cacheDir/imports/<时间戳>/。 */
    private fun newImportDir(): File {
        val dir = File(File(appActivity.cacheDir, "imports"), System.currentTimeMillis().toString())
        if (!dir.exists() && !dir.mkdirs()) {
            throw IOException("无法创建导入目录 ${dir.absolutePath}")
        }
        return dir
    }

    private fun copyUriToFile(uri: Uri, destDir: File, preferredName: String?): File {
        if (!destDir.exists()) destDir.mkdirs()
        val displayName = preferredName ?: queryDisplayName(uri) ?: "imported_${System.currentTimeMillis()}"
        val safeName = sanitizeName(displayName)
        var target = File(destDir, safeName)
        var index = 1
        while (target.exists()) {
            target = File(destDir, "${index}_$safeName")
            index++
        }
        val input = appActivity.contentResolver.openInputStream(uri)
            ?: throw IOException("无法读取 $uri")
        input.use { source ->
            FileOutputStream(target).use { output -> source.copyTo(output) }
        }
        return target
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
        return if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") "unnamed" else cleaned.take(120)
    }
}
