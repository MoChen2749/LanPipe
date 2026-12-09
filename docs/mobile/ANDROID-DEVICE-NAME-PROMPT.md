# 提示词：Android 设备名读取验证（交给测试端 AI）

> 目标：验证 LanPipe 在国产 ROM（ColorOS / HyperOS / OriginOS / EMUI 等）上能否读到手机「设置 → 关于本机」里显示的名称，并定位读不到时的原因。
> 适用对象：测试环境中的 AI/人工测试者。所有命令均为只读采集，不要修改手机系统设置。

## 一、准备

1. 安装本次构建的 APK：`artifacts\LanPipe_0.1.3_arm64-android.apk`（测试机需先卸载旧版，签名不同）。
2. 打开应用一次，停留在首页（发送页）。
3. 手机已连接 ADB，`adb devices` 能看到设备。

## 二、期望行为

- 应用右上角标题栏显示「本机 · <手机名称> · #<短ID>」。
- 首次启动时若显示名仍是默认 `LanPipe-Device`，应用会自动改成手机系统名称（只改一次，之后用户手动改名不会被覆盖）。
- 设置页「设备显示名」输入框应是手机名称。
- 诊断页「设备名」= 手机名称，「设备名来源」= 命中的来源 key。

## 三、采集步骤

### 1. 记录系统侧的名称与属性

```bash
adb shell settings get global device_name
adb shell settings get secure bluetooth_name
adb shell settings get system device_name
adb shell getprop ro.product.marketname
adb shell getprop ro.product.vendor.marketname
adb shell getprop ro.product.odm.marketname
adb shell getprop ro.vendor.oplus.market.name
adb shell getprop ro.oppo.market.name
adb shell getprop ro.vivo.market.name
adb shell getprop ro.config.marketing_name
adb shell getprop ro.product.model
adb shell getprop ro.product.brand
```

同时手动确认手机「设置 → 关于本机 → 设备名称」显示的文字，记录下来。

### 2. 记录应用内的结果

- 截图首页标题栏（含设备名）。
- 截图「设置」页的设备显示名输入框。
- 截图「诊断」页：
  - 「设备名」
  - 「设备名来源」
- 若界面仍是 `LanPipe-Device`，说明读取失败，继续第 3 步。

### 3. 读取日志

```bash
adb logcat -c
adb shell am force-stop com.lanpipe.desktop
adb shell am start -n com.lanpipe.desktop/.MainActivity
sleep 4
adb logcat -d | grep -i lanpipe-native | grep -i deviceName
```

期望能看到类似：

```
deviceName name=OnePlus 13 source=ro.vendor.oplus.market.name sdk=35
```

- `name=` 是最终采用的名称，`source=` 是命中的来源。
- 如果 `source=build.model`，说明系统设置与厂商市场名属性都没读到，只拿到了机型代号。
- 如果日志里没有 `deviceName` 行，应用可能没触发自动改名：检查设置页显示名是否已被手动改过、或重装后重试。

### 4. 应用文件日志（辅助）

```bash
adb shell run-as com.lanpipe.desktop cat cache/LanPipe/lanpipe.log | tail -30
```

（若为 release 包无法 run-as，改用外部私有目录：
`adb shell cat /storage/emulated/0/Android/data/com.lanpipe.desktop/files/lanpipe.log | tail -30`）

## 四、判定与回传

请回传以下内容（截图 + 文本）：

| 项 | 示例 |
|---|---|
| 手机型号 / ROM | OnePlus 13 / ColorOS 15 (Android 15) |
| 系统设置里的名称 | OnePlus 13 |
| 应用标题栏名称 | OnePlus 13 |
| 诊断页「设备名」/「设备名来源」 | OnePlus 13 / `ro.vendor.oplus.market.name` |
| logcat 的 `deviceName` 行 | 原文 |
| 各 `settings get` / `getprop` 输出 | 原文 |
| 是否与系统名称一致 | 是 / 否 |

## 五、已知边界（不用当 bug 报）

- 若用户手动改过应用内「设备显示名」，应用不会再用系统名称覆盖（这是有意设计）。
- 部分 ROM 的「关于本机」名称保存在私有数据库里，公开 API 拿不到，此时会退化为厂商市场名或 `Build.MODEL`（机型代号），这是预期内的降级。
- 同一台设备不同系统语言下市场名可能不同（如 `ro.vendor.oplus.market.enname` 是英文名），应用优先取中文名。

## 六、失败时最有用的三条信息

1. `adb logcat -d | grep deviceName` 的完整输出（能直接看出命中哪个来源）。
2. 手机「关于本机」名称的截图（判断是否本来就有私有名称）。
3. `adb shell getprop > props.txt` 后，在文件里搜索该名称文本，找到它为空的属性 key 也一并回传。
