# Android 旧内核兼容与系统分享：测试提示词

把下面整段发给测试环境的 AI（它只需要 `adb` 和这台手机），让它按步骤取证并回传结果。

---

## 背景

应用 **LanPipe**（包名 `com.lanpipe.desktop`，Tauri + WebView 前端）在两台旧设备上要验证两件事：

1. **白屏问题**：Android 10 / MIUI 12.0.6、System WebView **83.0.4103.101** 打开后整页白，疑似前端没起来。已做兼容层（`Element.replaceChildren`、`String.replaceAll` 兜底，构建目标降到 Chrome 83）并加了启动失败面板。需要确认是否修好；没修好要拿到白屏时的内核版本与报错文本。
2. **系统分享接入**：在文件管理器里长按文件 → 分享，列表里应能看到「LanPipe」，选择后应用应打开并把它放进待发送区。

## 设备与版本信息（先采集）

```bat
adb shell getprop ro.product.model
adb shell getprop ro.build.version.release
adb shell getprop ro.build.version.sdk
adb shell dumpsys webviewupdate | findstr /i "Current WebView package"
adb shell dumpsys package com.lanpipe.desktop | findstr /i "versionName"
```

## 一、白屏验证

1. 安装 APK（换过签名，先卸载旧包）：

   ```bat
   adb uninstall com.lanpipe.desktop
   adb install -r "<APK 路径>"
   ```

2. 启动应用：

   ```bat
   adb shell am start -n com.lanpipe.desktop/.MainActivity
   ```

3. 等 15 秒，截图：

   ```bat
   adb exec-out screencap -p > shot-home.png
   ```

4. 判定：
   - **界面正常**（能看到「发送 / 拖入文件或文件夹 / 选择文件」等中文）：白屏已修复，直接进入第二步。
   - **仍然全白**：看是否出现一块深色的「启动失败」面板（标题一般是「启动失败」，内含 WebView 版本、UA、错误信息）。截图后把面板文字抄下来；如果没有面板，说明连兜底脚本都没跑起来，记录这一点。
   - 也可以让应用保持前台，用 `adb shell input keyevent KEYCODE_BACK` 后再进入，看是否偶发。

5. 取日志（**两处都要**）：

   ```bat
   adb logcat -d | findstr /i "chromium console boot-error lanpipe"
   adb shell "tail -c 4000 /storage/emulated/0/Android/data/com.lanpipe.desktop/files/lanpipe.log"
   ```

   如果 `files/lanpipe.log` 不存在，试用：

   ```bat
   adb shell "ls -la /storage/emulated/0/Android/data/com.lanpipe.desktop/files/"
   adb logcat -d -s RustStdoutStderr:V
   ```

6. 打开「设置」页确认界面元素是否完整（底部 5 个 Tab、卡片背景、圆角）；旧内核不支持 `color-mix()`，颜色可能偏灰、卡片阴影更平，这属于已知降级——只需要确认**文字清晰、按钮可点**。顺便看一眼「诊断 → 概览」里的 **WebView** 行，确认它显示的版本与第 0 步一致。

## 二、系统分享接入验证

1. 准备一个测试文件：

   ```bat
   echo hello-android-share > share-test.txt
   adb push share-test.txt /sdcard/Download/share-test.txt
   ```

2. **方式 A（手动，最贴近用户）**：打开系统「文件管理」→ 下载 → 长按 `share-test.txt` → 分享 → 在应用列表里找到「LanPipe」并点它。

   **方式 B（adb 直接拉起，省去点按）**：

   ```bat
   adb shell am start -a android.intent.action.SEND -t text/plain --grant-read-uri-permission -n com.lanpipe.desktop/.MainActivity --eu android.intent.extra.STREAM "content://com.android.externalstorage.documents/document/primary%3ADownload%2Fshare-test.txt"
   ```

   部分系统（MIUI）对文档 URI 权限更严，方式 B 失败属正常，以方式 A 为准。

3. 期望结果：
   - 应用被拉起（或切回前台），停在 **发送** 页；
   - 「待发送」卡片显示 **1 项**、大小约 21 B，文件名为 `share-test.txt`；
   - 底部 toast：「已从系统分享加入待发送：1 项」；
   - 此时点「选择设备发送」应能选设备继续发送（不需要真发出去）。

4. 失败时取证：

   ```bat
   adb logcat -d | findstr /i "lanpipe share intent SharedPaths"
   adb shell "ls -la /storage/emulated/0/Android/data/com.lanpipe.desktop/cache/imports/ 2>nul"
   ```

   `run-as` 在 release 包上不可用，`cache` 目录一般也读不到，**以 logcat 为准**；关键成功日志是 `share intent: staged N/M file(s)` 与 `takeSharedPaths: N file(s)`。

## 回传清单

1. 设备型号 / Android 版本 / SDK / WebView 版本 / 应用 versionName。
2. 首页截图（正常或白屏都发）、白屏时「启动失败」面板文字。
3. `adb logcat` 里 `chromium`、`console`、`lanpipe` 相关行（原样贴，几十行即可）。
4. `files/lanpipe.log` 末尾 100 行左右。
5. 分享验证：用的方式 A 还是 B、应用是否出现、「待发送」是否出现该文件、toast 是否出现、失败时的 logcat。
6. 「设置」页与「诊断」页截图各一张（用来确认旧内核下的样式降级是否可接受）。

## 已知边界（不用报为 bug）

- 旧内核不支持毛玻璃/亚克力，Android 端本来就是纯色分层设计。
- 旧内核 `color-mix()` 不生效，次要文字颜色会偏浅；`gap` 需要 Chrome 84+，旧内核下卡片间距由 margin 兜底，可能略紧。
- 分享进来的文件会先复制到应用缓存（`cache/imports/shared-*`），大文件分享会等待复制完成再进入待发送区。
- 应用只能出现在「分享到」列表；「发送到」菜单（ACTION_SENDTO 等）不在支持范围。
