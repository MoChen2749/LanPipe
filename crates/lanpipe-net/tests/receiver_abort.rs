//! 发送方在传输中途断开（取消/崩溃/断网）时，接收端必须结束会话并上报 `Cancelled`，
//! 否则界面会永远停在「正在接收」。这里用原始帧模拟一个发到一半就跑掉的发送端。

use std::path::{Path, PathBuf};
use std::time::Duration;

use lanpipe_net::{start_receiver, TransferEvent};
use lanpipe_proto::{read_frame, write_frame, FrameType, ManifestEntry, Offer, MAX_CONTROL_FRAME, PROTOCOL_VERSION};
use tokio::net::TcpStream;
use tokio::time::timeout;

fn temp_root(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("lanpipe-abort-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn receiver_ends_session_when_sender_disconnects() {
    let state = temp_root("state");
    std::env::set_var("LANPIPE_STATE_DIR", &state);
    let dest = temp_root("dest");

    let (handle, mut events) = start_receiver("127.0.0.1:0".parse().unwrap(), dest)
        .await
        .unwrap();
    let addr = handle.local_addr;

    let mut control = TcpStream::connect(addr).await.unwrap();
    let offer = Offer {
        version: PROTOCOL_VERSION,
        session_id: "abort-test-session".to_string(),
        root_name: "abort-test".to_string(),
        entries: vec![ManifestEntry {
            id: 0,
            path: "half.bin".to_string(),
            size: 8 * 1024 * 1024,
            mtime_ms: 0,
            is_dir: false,
        }],
        total_bytes: 8 * 1024 * 1024,
        manifest_digest: String::new(),
        sender_name: "断线的手机".to_string(),
    };
    let payload = serde_json::to_vec(&offer).unwrap();
    write_frame(&mut control, FrameType::Offer, 0, 0, &payload)
        .await
        .unwrap();

    // 接收端先回 Accept 并上报 Incoming；这里要读掉 Accept，模拟真实发送端建立会话。
    let (ty, _, _, _) = timeout(
        Duration::from_secs(5),
        read_frame(&mut control, MAX_CONTROL_FRAME),
    )
    .await
    .expect("应在 5 秒内收到 Accept")
    .expect("读取 Accept 帧失败")
    .expect("连接在 Accept 前关闭");
    assert_eq!(ty, FrameType::Accept);
    let mut saw_incoming = false;
    let incoming = timeout(Duration::from_secs(5), async {
        while let Some(ev) = events.recv().await {
            if let TransferEvent::Incoming { peer_name, .. } = &ev {
                assert_eq!(peer_name, "断线的手机");
                saw_incoming = true;
                break;
            }
        }
    })
    .await;
    incoming.expect("应在 5 秒内收到 Incoming");
    assert!(saw_incoming);

    // 发送方直接断开（等价于安卓端点了停止发送）。
    drop(control);

    let cancelled = timeout(Duration::from_secs(5), async {
        while let Some(ev) = events.recv().await {
            if let TransferEvent::Cancelled { direction, .. } = &ev {
                assert_eq!(direction, "receive");
                return;
            }
        }
        panic!("事件通道提前关闭");
    })
    .await;
    assert!(cancelled.is_ok(), "发送方断开后接收端应上报 Cancelled，实际超时");
}

#[allow(dead_code)]
fn touch(_p: &Path) {}
