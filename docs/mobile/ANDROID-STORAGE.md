# Android 存储目录读写方案调研

目标：接收端能把文件保存到用户看得见的目录（如「下载」），而不是只能落在应用专属目录
`Android/data/com.lanpipe.desktop/files/...`。

## 1. 各版本的系统规则

|Android 版本|API|公共目录直接路径（`File`）|推荐做法|
|---|---|---|---|
|≤ 9|≤ 28|需要 `WRITE_EXTERNAL_STORAGE` 运行时权限，授权后可直接读写 `/sdcard/...`|申请 `WRITE_EXTERNAL_STORAGE`，直接用 `File`|
|10|29|**禁止**。分区存储（Scoped Storage）生效，即使有 `WRITE_EXTERNAL_STORAGE` 也无法 `File` 写公共目录|① `MediaStore.Downloads` 插入（无需权限）；② SAF 目录树|
|11+|30+|默认禁止；持有「所有文件访问」（`MANAGE_EXTERNAL_STORAGE`）时才可直接路径写|① `MANAGE_EXTERNAL_STORAGE`；② `MediaStore`；③ SAF 目录树|

补充事实：

- `requestLegacyExternalStorage="true"` 只在 `targetSdk <= 29` 时有效；本项目 `targetSdk = 37`，该开关会被忽略，不能作为方案。
- `MediaStore.Downloads` 从 API 29 开始提供。插入 `ContentValues`（`DISPLAY_NAME`、`MIME_TYPE`、`RELATIVE_PATH = "Download/LanPipe"`、`IS_PENDING`）后拿 `content://` URI，用 `ContentResolver.openOutputStream` 写入，最后把 `IS_PENDING` 置 0。写入的文件会出现在系统「下载」里，不需要任何存储权限。
- SAF（`ACTION_OPEN_DOCUMENT_TREE`）在所有版本可用：用户选一个目录，`takePersistableUriPermission` 持久化授权，之后用 `DocumentFile` / `ContentResolver` 在该目录下建目录、写文件。授权可跨重启保留。
- 结论：**没有任何单一 API 能在所有版本上「直接按路径写用户目录」**。要覆盖低版本，必须按版本分支：≤28 走直接路径 + 权限；29 走 MediaStore；30+ 走「所有文件访问」或 MediaStore；想支持任意用户目录则统一加 SAF。

## 2. 落地设计（LanPipe）

接收引擎保持写入应用专属目录（可写、无需权限、支持断点续传与哈希校验），
传输结束后再做一次「导出」到用户目录，分三个目标：

1. **下载目录**（默认，跨版本可用）
   - API ≤ 28：申请 `WRITE_EXTERNAL_STORAGE`，`File` 直接写到 `/sdcard/Download/LanPipe`；
   - API ≥ 29：`MediaStore.Downloads` 逐个文件插入 `Download/LanPipe/<接收目录名>/...`，写完 `IS_PENDING=0`。
2. **自选文件夹**（SAF）
   - 任意版本：`ACTION_OPEN_DOCUMENT_TREE` 选目录 → 持久化授权 → 递归写入所选目录。
3. **应用专属目录**（保持现状，作为兜底与默认）

导出操作在接收页「保存到」入口手动触发（避免大目录自动复制翻倍 IO），完成后提示文件数、字节数与目标位置。

实现要点：

- 原生（Kotlin）新增命令：`storageTargets`（版本能力探测）、`requestLegacyWrite`（≤28 权限）、
  `pickReceiveTree`（SAF 选目录 + 持久化）、`publishTree`（按目标类型递归复制，返回文件数/字节数）。
- Rust `mobile.rs` 逐一封装并注册；前端 `src/actions.ts` 增加 `exportReceived()`。
- 权限清单：`WRITE_EXTERNAL_STORAGE`（`maxSdkVersion=28`）、`READ_EXTERNAL_STORAGE`（`maxSdkVersion=32`）、
  `MANAGE_EXTERNAL_STORAGE`（API 30+，用于「直接写下载目录」以外的场景）。
- 兼容性注意：MediaStore 的 `RELATIVE_PATH` 只接受 `Download/...` 这类相对路径；同名文件用 `DISPLAY_NAME` 去重；
  SAF 写入大文件要用流式复制，避免一次性读入内存。

## 3. 当前进度

- 已实现：Android 9 及以下申请 `WRITE_EXTERNAL_STORAGE` 后可直接把接收目录设为公共「下载」；
  Android 10 检测到不能直接写时给出明确提示（不再静默失败）。
- 待实现：`MediaStore` 导出（Android 10+ 的「下载」目标）与 SAF 自选目录导出，见上面的落地设计。
