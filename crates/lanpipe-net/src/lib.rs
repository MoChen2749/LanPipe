//! LanPipe 网络层：设备发现与 LP/1 传输引擎。

pub mod discovery;
pub mod journal;
pub mod transfer;

use std::sync::OnceLock;

static LOGGER: OnceLock<fn(&str)> = OnceLock::new();

/// 注册日志回调，让宿主应用把网络层日志写进自己的日志文件（移动端 logcat 读不到 eprintln）。
pub fn set_logger(f: fn(&str)) {
    let _ = LOGGER.set(f);
}

/// 网络层内部日志：设置了回调就走回调，否则退回 stderr。
pub(crate) fn log(msg: &str) {
    match LOGGER.get() {
        Some(f) => f(msg),
        None => eprintln!("[lanpipe] {msg}"),
    }
}

pub use discovery::{start_discovery, DiscoveryDiag, DiscoveryEvent, DiscoveryHandle, PeerInfo};
pub use transfer::{
    send_paths, send_paths_cancellable, start_receiver, CancelHandle, ReceiverHandle,
    TransferEvent, TRANSFER_CANCELLED,
};

/// 公告周期（毫秒）。
pub const ANNOUNCE_INTERVAL_MS: u64 = discovery::ANNOUNCE_INTERVAL_MS;
/// 对端超时（毫秒）。
pub const PEER_TIMEOUT_MS: u64 = discovery::PEER_TIMEOUT_MS;
