# Android 真机收发/发现排障提示词

把下面整段交给具备 adb 权限的测试环境 AI 执行，让它收集结果后回传。

---

## 背景

LanPipe 是局域网文件传输应用：UDP 53310 做设备发现（多播 + 子网广播 + 单播回执），TCP 53311 传数据。
Android 端偶发「双方互搜不到」「直连 IP 也发不出去」。Windows 端与模拟器端均已验证正常，
需要真机日志定位是网络层（收不到包）还是解析/接口选择层（收到了但没登记设备）。

APK：`LanPipe_0.1.2_arm64-android.apk`（arm64，debug 证书签名；与旧调试包签名不同，安装前先卸载）。

## 环境要求

- adb 可用，手机已开启 USB 调试并授权。
- 手机与电脑在同一个 Wi-Fi 局域网（同一网段、同一子网掩码）。
- 记录：手机型号、Android 版本、Wi-Fi 频段（2.4G/5G）、路由器型号；手机上是否安装了 VPN/代理/加速器类应用（Clash、v2ray、AdGuard、游戏加速器等），测试时是否开启。

## 步骤

1. 安装并启动

```bash
adb uninstall com.lanpipe.desktop || true
adb install -r LanPipe_0.1.2_arm64-android.apk
adb shell am start -n com.lanpipe.desktop/.MainActivity
```

2. 等待 15 秒（让发现服务跑几轮），然后清空并读取应用日志：

```bash
adb shell "rm -f /storage/emulated/0/Android/data/com.lanpipe.desktop/files/lanpipe.log"
# 等 15 秒后
adb shell "tail -n 200 /storage/emulated/0/Android/data/com.lanpipe.desktop/files/lanpipe.log"
```

3. 截图诊断页（应用内「诊断」页，滚动到「局域网发现」卡片），并把卡片字段抄录：

```bash
adb shell screencap -p /sdcard/lp-diag.png && adb pull /sdcard/lp-diag.png .
```

需要抄录：版本、构建时间、短 ID、网络（接口名 + 地址 + 掩码）、收包/已解析、公告轮次、发送失败、在线设备、本机地址、Wi-Fi 网卡。

4. 网络基础信息：

```bash
adb shell ip addr
adb shell ip route
adb shell dumpsys connectivity | head -120
adb shell "cmd wifi status" || adb shell "dumpsys wifi | head -60"
```

5. 电脑侧对照：

```powershell
ipconfig
netstat -ano | findstr 53311
netstat -ano | findstr 53310
arp -a
ping <手机IP>
```

6. 主动探测（关键）：

先在电脑上持续发公告包到手机 UDP 53310（PowerShell，把 IP 换成手机当前 Wi-Fi 地址）：

```powershell
$json = '{"v":1,"addrs":["PC_IP"],"id":"debug-probe-1","name":"DEBUG-PC","port":53311}'
$bytes = [Text.Encoding]::UTF8.GetBytes($json)
$udp = New-Object System.Net.Sockets.UdpClient
$ep = New-Object System.Net.IPEndPoint ([System.Net.IPAddress]::Parse("PHONE_IP")), 53310
1..6 | ForEach-Object { [void]$udp.Send($bytes, $bytes.Length, $ep); Start-Sleep -Milliseconds 1500 }
$udp.Close()
```

发送后立刻再看应用日志与诊断页：

- 日志出现 `discovery: rx ...B from ...` → 收包链路通，问题在解析/登记/接口选择。
- 日志完全没有 `rx` → 网络层不通（见下方判读表）。

7. 反向：电脑 `nc` / PowerShell UDP 监听 53310，手机点「刷新」，看电脑能否收到手机的公告包。

## 判读表

| 诊断字段 | 含义 | 结论 |
|---|---|---|
| 收包 一直 0 | 一个 UDP 包都没收到 | 网络层：AP 隔离/不同子网/防火墙/包被系统丢弃 |
| 收包增长但「已解析」不增长 | 收到非本协议包 | 端口被其它程序占用或收到杂包 |
| 收包/已解析都增长但「在线设备」0 | 解析成功但被过滤 | 看日志 `peer up` 行是否出现；若只有本机 id 则是自己回环 |
| 「发送失败」持续上涨 | 公告发送失败 | 出口接口错误（VPN/蜂窝）或广播被拒 |
| 「Wi-Fi 网卡」不是 192.168.x.x | 选错接口 | 需求日志 `discovery: android multicast iface` |
| 「本机地址」里没有 wlan0 地址 | 接口枚举缺失 | Wi-Fi 未连上或系统权限限制 |

日志关键行：

- `bindProcessToNetwork(wifi=`：进程是否成功绑定 Wi-Fi（监听回调注册后 Wi-Fi 上线会再次打印）
- `wifi network callback registered`：Wi-Fi 网络回调是否注册
- `discovery: android multicast iface <ip>`：多播出口选择
- `discovery: android announce targets [...]`：公告目标（多播 / 子网广播 / 受限广播）
- `peer up <name> <addr>`：成功登记一台设备
- `discovery: rx <n>B from <addr>`：收到的 UDP 包

## 回传内容

1. 设备/系统/路由器/VPN 信息；
2. 诊断页截图 + 抄录字段；
3. `lanpipe.log` 全量（`adb pull` 该文件）；
4. `ip addr` / `ip route` / `dumpsys connectivity` 片段；
5. 主动探测后日志与诊断的变化（收包是否增加、是否出现 `peer up`）；
6. 电脑侧 `netstat` 与本机 IP 列表。
