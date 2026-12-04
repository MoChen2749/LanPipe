//! 取消传输（接收端侧）：`ReceiverHandle::cancel_active()` 立即停止会话，
//! 保留未完成的 `.lp-part` 与 journal，供之后同一清单断点续传。

use std::path::{Path, PathBuf};
use std::time::Duration;

use lanpipe_net::{send_paths_cancellable, start_receiver, CancelHandle, TransferEvent};
use tokio::time::timeout;

fn temp_root(tag: &str) -> PathBuf {
    // 工作区内的二进制受沙箱限制只能写工作区，这里用 cargo 提供的 target/tmp 作根。
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("lanpipe-cancel-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(path: &Path, bytes: usize) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, vec![b'c'; bytes]).unwrap();
}

fn has_part_file(root: &Path) -> bool {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().ends_with(".lp-part"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn receiver_cancel_stops_transfer_keeps_part_and_journal() {
    let state = temp_root("state");
    // journal 固定写到 LANPIPE_STATE_DIR；本文件只有一个测试，独占该进程的环境变量。
    std::env::set_var("LANPIPE_STATE_DIR", &state);

    let src = temp_root("src");
    let dest = temp_root("dest");
    for i in 0..4 {
        write_file(&src.join(format!("file{i}.bin")), 16 * 1024 * 1024);
    }

    let (mut receiver, mut events) = start_receiver("127.0.0.1:0".parse().unwrap(), dest.clone())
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

    let mut cancelled: Option<(String, u64, u64)> = None;
    let mut received = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while cancelled.is_none() && !received {
        assert!(tokio::time::Instant::now() < deadline, "等待取消事件超时");
        tokio::select! {
            ev = events.recv() => {
                match ev {
                    // 收到第一个「接收端文件进度」就取消：此时还有大量数据没落地。
                    Some(TransferEvent::FileProgress { direction, done, .. })
                        if direction == "receive" && done > 0 =>
                    {
                        receiver.cancel_active();
                    }
                    Some(TransferEvent::Cancelled { direction, files_done, bytes_done, .. }) => {
                        cancelled = Some((direction, files_done, bytes_done));
                    }
                    Some(TransferEvent::Received { .. }) => {
                        received = true;
                    }
                    _ => {}
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
    }
    assert!(!received, "取消后不应收到 Received");
    let (direction, files_done, bytes_done) = cancelled.expect("应收到 receive 方向的 Cancelled");
    assert_eq!(direction, "receive");
    assert!(bytes_done > 0, "取消时应已写入部分字节");
    assert!(files_done < 4, "取消时不应完成全部文件（{files_done}/4）");

    // 发送端因接收端关闭连接而失败（不是 Ok），且不会上报 Sent。
    let send_result = timeout(Duration::from_secs(30), send)
        .await
        .expect("发送任务超时")
        .expect("发送任务 panic");
    assert!(
        send_result.is_err(),
        "接收端取消后发送端不应成功: {send_result:?}"
    );
    let mut sent = false;
    while let Ok(Some(ev)) = timeout(Duration::from_millis(200), send_events.recv()).await {
        if matches!(ev, TransferEvent::Sent { .. }) {
            sent = true;
        }
    }
    assert!(!sent, "取消后发送端不应上报 Sent");

    // .lp-part 与 journal 都必须保留（不删除），否则无法断点续传。
    assert!(has_part_file(&dest), "取消后应保留未完成的 .lp-part 文件");
    let journal_dir = state.join("journals");
    assert!(journal_dir.is_dir(), "journal 目录应存在");
    let journal_files = std::fs::read_dir(&journal_dir).unwrap().count();
    assert!(journal_files > 0, "取消后 journal 文件应保留");

    receiver.stop();
}
