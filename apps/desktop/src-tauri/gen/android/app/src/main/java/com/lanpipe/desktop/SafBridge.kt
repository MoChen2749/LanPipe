package com.lanpipe.desktop

import android.content.Context
import android.net.Uri
import java.io.IOException

/**
 * 内容 URI → 只读文件描述符的 JNI 桥，供 Rust 侧 `src/android.rs` 调用。
 *
 * 零暂存发送：Android 选择器返回的 `content://` URI 不复制、不落盘；发送时 Rust 通过
 * [openFd] 按需取一个只读 FD（`openFileDescriptor(uri, "r")`），把 FD 所有权交给 Rust
 * （`detachFd()`，由 Rust 用 `File::from_raw_fd` 包装并负责关闭）。
 */
object SafBridge {
    @JvmStatic
    fun openFd(context: Context, uri: String): Int {
        val parsed = Uri.parse(uri)
        val pfd = try {
            context.contentResolver.openFileDescriptor(parsed, "r")
        } catch (e: SecurityException) {
            throw IOException("没有读取该文件的权限：$uri", e)
        } catch (e: Exception) {
            throw IOException("无法打开文件：${e.message ?: e.javaClass.simpleName}", e)
        } ?: throw IOException("无法打开文件（系统未返回文件描述符）：$uri")
        return try {
            pfd.detachFd()
        } finally {
            runCatching { pfd.close() }
        }
    }
}
