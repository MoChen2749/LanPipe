//! LanPipe 网络层：设备发现与 LP/1 传输引擎。

/// 详细诊断日志：debug 构建输出，release 构建整条语句展开为空、不求值参数。
///
/// 只用于逐包 / 逐轮 / 逐网卡这类排障细节。release 需要保留的关键日志（会话建立、
/// 错误与 errno、本机地址/接口摘要、peer 上下线、收发失败原因）直接调用 [`log`]。
#[cfg(debug_assertions)]
macro_rules! debug_log {
    ($($arg:tt)*) => {
        $crate::log(&format!($($arg)*))
    };
}

/// release 构建下 [`debug_log!`] 不产生任何输出，也不求值 format 参数。
#[cfg(not(debug_assertions))]
macro_rules! debug_log {
    ($($arg:tt)*) => {{}};
}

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
    send_items_cancellable_named, send_paths, send_paths_cancellable,
    send_paths_cancellable_named, start_receiver, CancelHandle, FdOpener, ReceiverHandle, SendItem,
    Source, TransferEvent, TRANSFER_CANCELLED,
};

/// 公告周期（毫秒）。
pub const ANNOUNCE_INTERVAL_MS: u64 = discovery::ANNOUNCE_INTERVAL_MS;
/// 对端超时（毫秒）。
pub const PEER_TIMEOUT_MS: u64 = discovery::PEER_TIMEOUT_MS;
