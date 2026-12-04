//! 取消传输（发送端侧）：`send_paths_cancellable` 在中途取消后返回
//! `TRANSFER_CANCELLED`、上报 send 方向的 `Cancelled`，且不报 `Sent` / `Failed`；
//! 接收端已写入的 `.lp-part` 保留。

use std::path::{Path, PathBuf};
use std::time::Duration;

use lanpipe_net::{
    send_paths_cancellable, start_receiver, CancelHandle, TransferEvent, TRANSFER_CANCELLED,
};
use tokio::time::timeout;

fn temp_root(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("lanpipe-send-cancel-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(path: &Path, bytes: usize) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, vec![b's'; bytes]).unwrap();
}

fn has_part_file(root: &Path) -> bool {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().ends_with(".lp-part"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sender_cancel_returns_cancelled_without_sent() {
    let state = temp_root("state");
    // journal 固定写到 LANPIPE_STATE_DIR；本文件只有一个测试，独占该进程的环境变量。
    std::env::set_var("LANPIPE_STATE_DIR", &state);

    let src = temp_root("src");
    let dest = temp_root("dest");
    for i in 0..3 {
        write_file(&src.join(format!("big{i}.bin")), 32 * 1024 * 1024);
    }

    let (mut receiver, _events) = start_receiver("127.0.0.1:0".parse().unwrap(), dest.clone())
        .await
        .expect("启动接收端");
    let addr = receiver.local_addr;

    let (tx, mut send_events) = tokio::sync::mpsc::unbounded_channel();
    let cancel = CancelHandle::new();
    let src_for_send = src.clone();
    let send_cancel = cancel.clone();
    let send = tokio::spawn(async move {
        send_paths_cancellable(addr, vec![src_for_send], 1, tx, send_cancel).await
    });

    // 等到第一个发送端文件进度后立刻取消（此时流里还有大量数据没发）。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待发送端文件进度超时"
        );
        match timeout(Duration::from_millis(500), send_events.recv()).await {
            Ok(Some(TransferEvent::FileProgress { direction, done, .. }))
                if direction == "send" && done > 0 =>
            {
                cancel.cancel();
                break;
            }
            Ok(Some(_)) => {}
            Ok(None) => panic!("发送事件通道提前关闭"),
            Err(_) => {}
        }
    }

    let send_result = timeout(Duration::from_secs(30), send)
        .await
        .expect("发送任务超时")
        .expect("发送任务 panic");
    assert_eq!(send_result, Err(TRANSFER_CANCELLED.to_string()));

    let mut cancelled: Option<(String, u64, u64)> = None;
    let mut sent = false;
    while let Ok(Some(ev)) = timeout(Duration::from_millis(200), send_events.recv()).await {
        match ev {
            TransferEvent::Cancelled {
                direction,
                files_done,
                bytes_done,
                ..
            } => cancelled = Some((direction, files_done, bytes_done)),
            TransferEvent::Sent { .. } => sent = true,
            TransferEvent::Failed { message, .. } => {
                panic!("取消不应上报 Failed: {message}")
            }
            _ => {}
        }
    }
    assert!(!sent, "取消后不应上报 Sent");
    let (direction, files_done, bytes_done) = cancelled.expect("应收到 send 方向的 Cancelled");
    assert_eq!(direction, "send");
    assert!(bytes_done > 0, "取消时应已发出部分字节");
    assert!(files_done < 3, "取消时不应完成全部文件（{files_done}/3）");

    // 接收端已写入的部分保留为 .lp-part，供续传。
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(has_part_file(&dest), "取消后接收端应保留 .lp-part 文件");

    receiver.stop();
}
