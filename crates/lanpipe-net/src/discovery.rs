//! 局域网发现：UDP 多播 + 受限广播，周期公告；对端超时下线。

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lanpipe_proto::{DEFAULT_UDP_PORT, MULTICAST_GROUP};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;
use tokio::time;

pub const ANNOUNCE_INTERVAL_MS: u64 = 2000;
pub const PEER_TIMEOUT_MS: u64 = 5000;

#[derive(Debug, Clone)]
pub struct PeerInfo {
    pub id: String,
    pub name: String,
    pub addr: SocketAddrV4,
}

#[derive(Debug)]
pub enum DiscoveryEvent {
    Up(PeerInfo),
    Down(String),
}

#[derive(Debug, Serialize, Deserialize)]
struct Announce {
    #[serde(default)]
    addrs: Vec<String>,
    v: u8,
    id: String,
    name: String,
    port: u16,
}

/// 发现服务诊断快照（诊断页用，便于真机上判断「收不到广播」还是「解析/过滤」问题）。
#[derive(Debug, Clone, Serialize)]
pub struct DiscoveryDiag {
    pub udp_port: u16,
    /// 收到的 UDP 报文数（含自身广播回环）。
    pub rx_packets: u64,
    /// 成功解析为 Announce 的报文数。
    pub rx_parsed: u64,
    /// 已发出的公告轮次。
    pub announce_rounds: u64,
    /// 公告/回执发送失败次数（权限、无路由、网卡不可用等）。
    pub tx_errors: u64,
    /// 当前在线对端数。
    pub peer_count: usize,
    /// 本机非回环 IPv4。
    pub local_addrs: Vec<String>,
    /// Android 上实际用于发现/多播的 Wi-Fi 地址。
    pub wifi_iface: Option<String>,
}

pub struct DiscoveryHandle {
    pub udp_port: u16,
    tasks: Vec<JoinHandle<()>>,
    /// 触发一次立即公告（前端「刷新」按钮用），不等 2s 周期。
    kick: mpsc::Sender<()>,
    rx_packets: Arc<AtomicU64>,
    rx_parsed: Arc<AtomicU64>,
    announce_rounds: Arc<AtomicU64>,
    tx_errors: Arc<AtomicU64>,
    peers: Arc<Mutex<HashMap<String, (PeerInfo, Instant)>>>,
    /// 本机地址与当前首选接口（Android 上会随 Wi-Fi 上线/切换刷新）。
    net_info: Arc<Mutex<(Vec<String>, Option<String>)>>,
}

impl Drop for DiscoveryHandle {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

impl DiscoveryHandle {
    /// 请求立刻广播一次公告；通道满时忽略（下一次周期公告会补上）。
    pub fn announce_now(&self) {
        let _ = self.kick.try_send(());
    }

    /// 读取诊断计数（诊断页展示；不阻塞，取不到锁时在线数按 0 处理）。
    pub fn diag(&self) -> DiscoveryDiag {
        let peer_count = self.peers.try_lock().map(|m| m.len()).unwrap_or(0);
        let (local_addrs, wifi_iface) = self
            .net_info
            .try_lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        DiscoveryDiag {
            udp_port: self.udp_port,
            rx_packets: self.rx_packets.load(Ordering::Relaxed),
            rx_parsed: self.rx_parsed.load(Ordering::Relaxed),
            announce_rounds: self.announce_rounds.load(Ordering::Relaxed),
            tx_errors: self.tx_errors.load(Ordering::Relaxed),
            peer_count,
            local_addrs,
            wifi_iface,
        }
    }

    pub fn stop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

/// 启动发现服务：监听 `udp_port`，周期向多播组与受限广播公告自身。
// release 下 debug_log! 为空，重试/逐网卡失败的错误变量只在 debug 日志里使用。
#[cfg_attr(not(debug_assertions), allow(unused_variables))]
pub async fn start_discovery(
    device_id: String,
    device_name: String,
    udp_port: u16,
    control_port: u16,
) -> Result<(DiscoveryHandle, mpsc::UnboundedReceiver<DiscoveryEvent>), String> {
    // 直接用 tokio 建 socket：本机 Android（模拟器与真机一致）上把 socket2 建好的 fd
    // 交给 `UdpSocket::from_std` 会在 IO driver 注册阶段卡死，先用 tokio 自己建再改选项。
    let bind_addr: SocketAddr = SocketAddr::from(([0, 0, 0, 0], udp_port));
    // 重启（保存设置）时上一个 socket 可能还没被调度器真正释放，
    // 直接 bind 会偶发 EADDRINUSE；这里短重试，避免保存设置后网络起不来。
    let mut attempt = 0u32;
    let udp = loop {
        match UdpSocket::bind(bind_addr).await {
            Ok(sock) => break sock,
            Err(err) if attempt < 20 => {
                attempt += 1;
                // 重试细节仅 debug 保留；最终失败会以带 errno 的 Err 上抛并由调用方记录。
                debug_log!("discovery: 绑定 UDP {udp_port} 失败（{err}），100ms 后重试 {attempt}/20");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(err) => return Err(format!("绑定 UDP {udp_port} 失败: {err}")),
        }
    };
    {
        let sref = socket2::SockRef::from(&udp);
        sref.set_reuse_address(true).ok();
        sref.set_broadcast(true)
            .map_err(|e| format!("开启广播失败: {e}"))?;
    }
    #[cfg(not(target_os = "android"))]
    udp.set_multicast_loop_v4(true).ok();
    let group = Ipv4Addr::from(MULTICAST_GROUP);
    // Android 上默认接口可能是蜂窝网：显式把多播出口固定到 Wi-Fi 网卡，
    // 否则公告从移动数据发出，同网段的桌面端收不到。
    #[cfg(target_os = "android")]
    let android_ip = android_preferred_ipv4();
    #[cfg(target_os = "android")]
    match android_ip {
        Some(ip) => {
            // 多播出口固定到 Wi-Fi，否则默认路由可能落在蜂窝网上
            socket2::SockRef::from(&udp).set_multicast_if_v4(&ip).ok();
            crate::log(&format!("discovery: android multicast iface {ip}"));
        }
        None => crate::log("discovery: android 未找到 Wi-Fi 网卡（可能未连 Wi-Fi）"),
    }
    let join_ip = {
        #[cfg(target_os = "android")]
        {
            android_ip.unwrap_or(Ipv4Addr::UNSPECIFIED)
        }
        #[cfg(not(target_os = "android"))]
        {
            Ipv4Addr::UNSPECIFIED
        }
    };
    if let Err(e) = udp.join_multicast_v4(group, join_ip) {
        // 多播加入失败不致命，仍可用广播与手动 IP
        crate::log(&format!("discovery: 加入多播组失败(默认接口): {e}"));
        #[cfg(target_os = "android")]
        {
            let _ = udp.join_multicast_v4(group, Ipv4Addr::UNSPECIFIED);
        }
    }
    // 每块非回环网卡都加入多播组：Windows 上默认只挑一个接口，跨网段/VPN 多网卡时会漏收。
    // Android 上默认接口的加入已覆盖全部流量，逐网卡重复加入会返回 EADDRINUSE。
    #[cfg(not(target_os = "android"))]
    for iface in local_ipv4_ifaces() {
        if let Err(e) = udp.join_multicast_v4(group, iface) {
            // 逐网卡加入失败不致命（默认接口已加入），细节只在 debug 构建输出。
            debug_log!("discovery: 加入多播组失败({iface}): {e}");
        }
    }

    let udp = Arc::new(udp);
    let peers: Arc<Mutex<HashMap<String, (PeerInfo, Instant)>>> = Arc::new(Mutex::new(HashMap::new()));
    let rx_packets = Arc::new(AtomicU64::new(0));
    let rx_parsed = Arc::new(AtomicU64::new(0));
    let announce_rounds = Arc::new(AtomicU64::new(0));
    let tx_errors = Arc::new(AtomicU64::new(0));
    let local_addrs: Vec<String> = local_ipv4_ifaces()
        .into_iter()
        .map(|ip| ip.to_string())
        .collect();
    #[cfg(target_os = "android")]
    let wifi_iface: Option<String> = android_ip.map(|ip| ip.to_string());
    #[cfg(not(target_os = "android"))]
    let wifi_iface: Option<String> = None;
    // Android 上网络可能晚于进程就绪（先开 App 后连 Wi-Fi、VPN 切换）：公告循环按需刷新。
    let net_info: Arc<Mutex<(Vec<String>, Option<String>)>> =
        Arc::new(Mutex::new((local_addrs.clone(), wifi_iface.clone())));
    let (tx, rx) = mpsc::unbounded_channel();
    let (kick_tx, mut kick_rx) = mpsc::channel::<()>(4);

    // 公告循环（payload 同时供接收循环做单播回执）
    let announce_sock = Arc::clone(&udp);
    let payload = Arc::new(
        serde_json::to_vec(&Announce {
            v: 1,
            addrs: local_ipv4_ifaces().iter().map(|ip| ip.to_string()).collect(),
            id: device_id.clone(),
            name: device_name.clone(),
            port: control_port,
        })
        .unwrap_or_default(),
    );
    let payload_slot: Arc<Mutex<Arc<Vec<u8>>>> = Arc::new(Mutex::new(Arc::clone(&payload)));
    #[cfg(not(target_os = "android"))]
    let announce_payload = Arc::clone(&payload);
    #[cfg(target_os = "android")]
    let payload_ann = Arc::clone(&payload_slot);
    #[cfg(target_os = "android")]
    let net_info_ann = Arc::clone(&net_info);
    #[cfg(target_os = "android")]
    let ann_id = device_id.clone();
    #[cfg(target_os = "android")]
    let ann_name = device_name.clone();
    let announce_rounds_tx = Arc::clone(&announce_rounds);
    let announce_errors = Arc::clone(&tx_errors);
    let announce = tokio::spawn(async move {
        #[cfg(not(target_os = "android"))]
        let senders = build_iface_senders(udp_port);
        #[cfg(target_os = "android")]
        let mut last_ip = android_ip;
        #[cfg(target_os = "android")]
        let mut last_targets: Vec<SocketAddr> = Vec::new();
        // 发送失败日志限流：只在最初几次打印 errno 与目标，避免每 2 秒刷屏。
        let mut send_err_logged: u32 = 0;
        loop {
            #[cfg(not(target_os = "android"))]
            {
                if senders.is_empty() {
                    // 兜底：没有任何可用网卡时仍试着走默认路由
                    let mcast = SocketAddr::from((MULTICAST_GROUP, udp_port));
                    let bcast = SocketAddr::from(([255, 255, 255, 255], udp_port));
                    if announce_sock.send_to(&announce_payload, mcast).await.is_err()
                        || announce_sock.send_to(&announce_payload, bcast).await.is_err()
                    {
                        announce_errors.fetch_add(1, Ordering::Relaxed);
                    }
                } else {
                    for sender in &senders {
                        for target in &sender.targets {
                            if let Err(err) = sender.sock.send_to(&announce_payload, target) {
                                announce_errors.fetch_add(1, Ordering::Relaxed);
                                if send_err_logged < 3 {
                                    send_err_logged += 1;
                                    crate::log(&format!(
                                        "discovery: 公告发送失败 {target}: {err}"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            // Android 一律走 tokio socket：出口网卡通过 IP_MULTICAST_IF 固定到 Wi-Fi，
            // 广播地址按 Wi-Fi 子网计算，避免默认路由落在蜂窝网/VPN 上。
            //
            // 网络状态可能变化（先开 App 后连 Wi-Fi、VPN 开关、切换 Wi-Fi）：每轮重新取
            // 首选接口与目标地址，变化时刷新多播出口、公告 payload（供单播回执复用）
            // 和诊断快照，否则会一直用启动瞬间的错误地址（如 VPN 的 172.x）。
            #[cfg(target_os = "android")]
            {
                let ip = android_preferred_ipv4();
                if ip != last_ip {
                    last_ip = ip;
                    match ip {
                        Some(ip) => {
                            socket2::SockRef::from(&*announce_sock)
                                .set_multicast_if_v4(&ip)
                                .ok();
                            let _ = announce_sock.join_multicast_v4(group, ip);
                            crate::log(&format!("discovery: android multicast iface {ip}"));
                        }
                        None => {
                            crate::log("discovery: android 未找到 Wi-Fi 网卡（可能未连 Wi-Fi）")
                        }
                    }
                    let addrs: Vec<String> = local_ipv4_ifaces()
                        .into_iter()
                        .map(|a| a.to_string())
                        .collect();
                    let bytes = serde_json::to_vec(&Announce {
                        v: 1,
                        addrs: addrs.clone(),
                        id: ann_id.clone(),
                        name: ann_name.clone(),
                        port: control_port,
                    })
                    .unwrap_or_default();
                    *payload_ann.lock().await = Arc::new(bytes);
                    *net_info_ann.lock().await = (addrs, ip.map(|a| a.to_string()));
                }
                let targets = android_announce_targets(udp_port);
                if targets != last_targets {
                    last_targets = targets.clone();
                    debug_log!("discovery: android announce targets {targets:?}");
                }
                for target in &targets {
                    let bytes = payload_ann.lock().await.clone();
                    if let Err(err) = announce_sock.send_to(&bytes, *target).await {
                        announce_errors.fetch_add(1, Ordering::Relaxed);
                        if send_err_logged < 3 {
                            send_err_logged += 1;
                            crate::log(&format!("discovery: 公告发送失败 {target}: {err}"));
                        }
                    }
                }
            }
            announce_rounds_tx.fetch_add(1, Ordering::Relaxed);
            tokio::select! {
                _ = time::sleep(Duration::from_millis(ANNOUNCE_INTERVAL_MS)) => {}
                Some(()) = kick_rx.recv() => {}
            }
        }
    });

    // 接收循环
    let recv_sock = Arc::clone(&udp);
    let recv_peers = Arc::clone(&peers);
    let recv_tx = tx.clone();
    let self_id = device_id.clone();
    let rx_packets_rx = Arc::clone(&rx_packets);
    let rx_parsed_rx = Arc::clone(&rx_parsed);
    let reply_sock = Arc::clone(&udp);
    let reply_payload = Arc::clone(&payload_slot);
    let reply_errors = Arc::clone(&tx_errors);
    let recv = tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        let mut rx_count: u32 = 0;
        let mut reply_err_logged: u32 = 0;
        // 单播回执节流：同一地址 2 秒内只回一次
        let mut last_reply: HashMap<SocketAddr, Instant> = HashMap::new();
        crate::log(&format!("discovery: recv loop started on udp {udp_port}"));
        loop {
            let (n, from) = match recv_sock.recv_from(&mut buf).await {
                Ok(v) => v,
                Err(e) => {
                    crate::log(&format!("discovery: recv error {e}"));
                    continue;
                }
            };
            rx_packets_rx.fetch_add(1, Ordering::Relaxed);
            if rx_count < 20 {
                rx_count += 1;
                debug_log!("discovery: rx {n}B from {from}");
            }
            let msg = match serde_json::from_slice::<Announce>(&buf[..n]) {
                Ok(m) => m,
                Err(e) => {
                    crate::log(&format!("discovery: 公告解析失败 {e}"));
                    continue;
                }
            };
            rx_parsed_rx.fetch_add(1, Ordering::Relaxed);
            if msg.id == self_id {
                continue;
            }
            // 单播回执：对方能发过来，就说明单播路径可用；回一条自己的公告，
            // 让「广播被 AP/驱动过滤、但单播可达」的网络也能互相发现。
            let now = Instant::now();
            let due = last_reply
                .get(&from)
                .map(|t| now.duration_since(*t).as_millis() as u64 >= 2000)
                .unwrap_or(true);
            if due {
                last_reply.insert(from, now);
                let reply_bytes = reply_payload.lock().await.clone();
                if let Err(err) = reply_sock.send_to(&reply_bytes, from).await {
                    reply_errors.fetch_add(1, Ordering::Relaxed);
                    if reply_err_logged < 3 {
                        reply_err_logged += 1;
                        crate::log(&format!("discovery: 回执发送失败 {from}: {err}"));
                    }
                }
            }
            let SocketAddr::V4(v4) = from else { continue };
            let peer = PeerInfo {
                id: msg.id.clone(),
                name: msg.name,
                addr: pick_peer_addr(*v4.ip(), &msg.addrs, msg.port),
            };
            let mut map = recv_peers.lock().await;
            let is_new = !map.contains_key(&msg.id);
            map.insert(msg.id, (peer.clone(), Instant::now()));
            drop(map);
            if is_new {
                let _ = recv_tx.send(DiscoveryEvent::Up(peer));
            }
        }
    });

    // 超时清扫
    let sweep_peers = Arc::clone(&peers);
    let sweep_tx = tx;
    let sweep = tokio::spawn(async move {
        loop {
            time::sleep(Duration::from_millis(1000)).await;
            let now = Instant::now();
            let expired: Vec<String> = {
                let mut map = sweep_peers.lock().await;
                let ids: Vec<String> = map
                    .iter()
                    .filter(|(_, (_, seen))| now.duration_since(*seen).as_millis() as u64 > PEER_TIMEOUT_MS)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in &ids {
                    map.remove(id);
                }
                ids
            };
            for id in expired {
                let _ = sweep_tx.send(DiscoveryEvent::Down(id));
            }
        }
    });

    Ok((
        DiscoveryHandle {
            udp_port,
            tasks: vec![announce, recv, sweep],
            kick: kick_tx,
            rx_packets,
            rx_parsed,
            announce_rounds,
            tx_errors,
            peers,
            net_info,
        },
        rx,
    ))
}

/// 默认发现端口。
pub const fn default_udp_port() -> u16 {
    DEFAULT_UDP_PORT
}

/// 枚举非回环 IPv4 网卡地址。
fn local_ipv4_ifaces() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            if iface.is_loopback() {
                continue;
            }
            if let std::net::IpAddr::V4(ip) = iface.ip() {
                out.push(ip);
            }
        }
    }
    out.dedup();
    out
}

#[cfg(not(target_os = "android"))]
struct IfaceSender {
    sock: std::net::UdpSocket,
    targets: Vec<SocketAddr>,
}

/// 为每块网卡建一个发送 socket，并把多播出口固定到该网卡上（避免公告全从 WSL/VPN 虚拟网卡发出）。
#[cfg(not(target_os = "android"))]
fn build_iface_senders(udp_port: u16) -> Vec<IfaceSender> {
    let mut senders = Vec::new();
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return senders;
    };
    let group = SocketAddr::from((MULTICAST_GROUP, udp_port));
    let limited_bcast = SocketAddr::from(([255, 255, 255, 255], udp_port));
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        let std::net::IpAddr::V4(ip) = iface.ip() else {
            continue;
        };
        let sock = match socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::DGRAM,
            Some(socket2::Protocol::UDP),
        ) {
            Ok(s) => s,
            Err(_) => continue,
        };
        sock.set_reuse_address(true).ok();
        sock.set_broadcast(true).ok();
        if sock.bind(&SocketAddr::from(([0, 0, 0, 0], 0)).into()).is_err() {
            continue;
        }
        if sock.set_multicast_if_v4(&ip).is_err() {
            continue;
        }
        sock.set_multicast_loop_v4(true).ok();
        let std_sock = std::net::UdpSocket::from(sock);
        let mut targets = vec![group];
        if let Some(bcast) = subnet_broadcast(iface) {
            targets.push(SocketAddr::V4(SocketAddrV4::new(bcast, udp_port)));
        }
        targets.push(limited_bcast);
        senders.push(IfaceSender {
            sock: std_sock,
            targets,
        });
    }
    senders
}

/// 由网卡掩码推算子网定向广播地址。
#[cfg(not(target_os = "android"))]
fn subnet_broadcast(iface: if_addrs::Interface) -> Option<Ipv4Addr> {
    match iface.addr {
        if_addrs::IfAddr::V4(v4) => {
            let ip = u32::from(v4.ip);
            let mask = u32::from(v4.netmask);
            Some(Ipv4Addr::from(ip | !mask))
        }
        _ => None,
    }
}

/// 选择对端地址：优先与“主用网卡（默认路由出口）”同 /24 的候选，
/// 其次与任意本地网卡同 /24 的候选，最后退回公告包的源地址。
fn pick_peer_addr(src: Ipv4Addr, advertised: &[String], port: u16) -> SocketAddrV4 {
    let locals = local_ipv4_ifaces();
    let primary = primary_local_ip();
    let mut parsed: Vec<Ipv4Addr> = advertised
        .iter()
        .filter_map(|s| s.parse::<Ipv4Addr>().ok())
        .collect();
    if !parsed.contains(&src) {
        parsed.push(src);
    }
    if let Some(primary) = primary {
        if let Some(ip) = parsed.iter().find(|ip| same_24(**ip, primary)) {
            return SocketAddrV4::new(*ip, port);
        }
    }
    if let Some(ip) = parsed
        .iter()
        .find(|ip| locals.iter().any(|local| same_24(**ip, *local)))
    {
        return SocketAddrV4::new(*ip, port);
    }
    SocketAddrV4::new(src, port)
}

fn same_24(a: Ipv4Addr, b: Ipv4Addr) -> bool {
    let (a, b) = (a.octets(), b.octets());
    a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
}

/// Android：优先取 Wi-Fi/以太网地址，跳过蜂窝、VPN 与点对点虚拟网卡。
///
/// 手机常同时存在 `wlan0`、蜂窝 `rmnet*`、VPN `tun*`/`vgate*`。VPN 打开时默认路由会落在
/// 隧道里，若把隧道地址当成局域网地址，公告会从隧道发出（同网段收不到），诊断里也会
/// 显示错误的「Wi-Fi 网卡」。这里按名字排除虚拟网卡，并跳过 /31、/32 这类点对点地址。
#[cfg(target_os = "android")]
fn android_preferred_ipv4() -> Option<Ipv4Addr> {
    const VIRTUAL_PREFIXES: &[&str] = &[
        "tun", "tap", "vpn", "vgate", "wg", "ipsec", "clat", "dummy", "p2p", "rmnet", "ccmni",
        "pdp", "ppp", "sit", "gre",
    ];
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return primary_local_ip();
    };
    let mut lan: Option<Ipv4Addr> = None;
    let mut fallback: Option<Ipv4Addr> = None;
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        let if_addrs::IfAddr::V4(v4) = &iface.addr else {
            continue;
        };
        let name = iface.name.to_ascii_lowercase();
        if VIRTUAL_PREFIXES.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let prefix: u32 = v4.netmask.octets().iter().map(|b| b.count_ones()).sum();
        if prefix >= 31 {
            continue;
        }
        if name.starts_with("wlan") || name.starts_with("eth") || name.starts_with("wifi") {
            lan = Some(v4.ip);
            break;
        }
        if fallback.is_none() {
            fallback = Some(v4.ip);
        }
    }
    lan.or(fallback).or_else(primary_local_ip)
}

/// Android：公告目标 = 多播组 + Wi-Fi 子网定向广播 + 受限广播。
#[cfg(target_os = "android")]
fn android_announce_targets(udp_port: u16) -> Vec<SocketAddr> {
    let mut out = vec![SocketAddr::from((MULTICAST_GROUP, udp_port))];
    if let Some(ip) = android_preferred_ipv4() {
        if let Ok(ifaces) = if_addrs::get_if_addrs() {
            for iface in ifaces {
                if let if_addrs::IfAddr::V4(v4) = &iface.addr {
                    if v4.ip == ip {
                        let bcast = Ipv4Addr::from(u32::from(ip) | !u32::from(v4.netmask));
                        out.push(SocketAddr::V4(SocketAddrV4::new(bcast, udp_port)));
                        break;
                    }
                }
            }
        }
    }
    out.push(SocketAddr::from(([255, 255, 255, 255], udp_port)));
    out
}

/// 默认路由出口的本地 IPv4（不实际发包）。
fn primary_local_ip() -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V4(v4) => Some(*v4.ip()),
        _ => None,
    }
}
