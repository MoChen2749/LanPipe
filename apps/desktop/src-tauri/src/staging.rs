//! 待发送暂存（Rust 侧唯一真相）。
//!
//! 桌面路径与 Android 选择结果（`content://` URI + 元数据）统一存在这里，前端只保留摘要
//! （名称 / 文件数 / 字节数），避免大目录清单占用 JS 内存与 IPC 流量。
//!
//! 发送时由 [`crate::net::start_send`] 调 [`build_send_items`] 生成 `lanpipe_net::SendItem`：
//! - 桌面 / Android 直读路径：发送时遍历目录生成清单（与旧行为一致）；
//! - Android SAF 选择：直接使用选择阶段扫描好的条目（`content://` URI），发送时按需取 FD，
//!   不复制、不落暂存副本。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use lanpipe_net::{SendItem, Source};
use lanpipe_proto::ManifestEntry;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// Kotlin 侧一条选择结果（一个顶层文件或一个顶层目录）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionItem {
    /// 顶层显示名（内容 URI 场景使用；直读路径以真实文件名为准）。
    #[serde(default)]
    pub name: String,
    /// `file` 或 `dir`。
    #[serde(default)]
    pub kind: String,
    /// true：`path` 为真实文件系统路径；false：条目带 `content://` URI。
    #[serde(default)]
    pub direct: bool,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub entries: Vec<SelectionEntry>,
}

/// 一条 content URI 子条目；`dir=true` 的条目只用于保留空目录结构，不含 URI。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionEntry {
    /// 相对顶层根的路径（`kind=file` 时忽略）。
    #[serde(default)]
    pub rel: String,
    #[serde(default)]
    pub dir: bool,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub mtime: u64,
    #[serde(default)]
    pub uri: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    File,
    Dir,
}

#[derive(Debug, Clone)]
enum ItemSource {
    /// 真实文件系统路径（桌面 / Android 已获直读权限）。
    Direct { path: String },
    /// 选择阶段扫描好的内容 URI 条目（Android SAF，无直读权限）。
    Entries { entries: Vec<SelectionEntry> },
}

#[derive(Debug, Clone)]
struct StagedItem {
    name: String,
    kind: ItemKind,
    files: u64,
    bytes: u64,
    source: ItemSource,
    /// 去重键：直读=路径；内容=首条 URI/条目数/名称。
    key: String,
}

#[derive(Default)]
pub struct StagedState {
    items: Mutex<Vec<StagedItem>>,
}

/// 已暂存条目的摘要（前端只拿这个）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedItemInfo {
    /// 顶层显示名。
    pub name: String,
    /// 清单中该条目的顶层名（同名去重后：`name`、`name(2)`…），用于把逐文件进度归到本行。
    pub head: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedInfo {
    pub items: Vec<StagedItemInfo>,
    pub files: u64,
    pub bytes: u64,
}

fn modified_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 与 `lanpipe_net::transfer::collect_entries` 相同的顶层同名去重规则。
fn head_for(name: &str, used: &mut HashMap<String, u32>) -> String {
    let count = used.entry(name.to_string()).or_insert(0);
    *count += 1;
    if *count == 1 {
        name.to_string()
    } else {
        format!("{name}({})", *count)
    }
}

fn info_from(items: &[StagedItem]) -> StagedInfo {
    let mut used = HashMap::new();
    let mut out = StagedInfo::default();
    for it in items {
        let head = head_for(&it.name, &mut used);
        out.items.push(StagedItemInfo {
            name: it.name.clone(),
            head,
            files: it.files,
            bytes: it.bytes,
        });
        out.files += it.files;
        out.bytes += it.bytes;
    }
    out
}

fn top_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "item".into()
    } else {
        trimmed.to_string()
    }
}

/// 与旧 `summarize_paths` 一致的统计：文件数与非目录字节数（跳过符号链接）。
fn summarize_one(path: &Path, is_dir: bool, file_len: u64) -> Result<(u64, u64), String> {
    if !is_dir {
        return Ok((1, file_len));
    }
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in walkdir::WalkDir::new(path).follow_links(false) {
        let entry = entry.map_err(|e| format!("遍历失败: {e}"))?;
        let ft = entry.file_type();
        if ft.is_dir() || ft.is_symlink() {
            continue;
        }
        files += 1;
        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
    }
    Ok((files, bytes))
}

fn build_direct_items(paths: &[String]) -> Result<Vec<StagedItem>, String> {
    let mut out = Vec::new();
    for raw in paths {
        let path = PathBuf::from(raw);
        let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("无法读取 {raw}: {e}"))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let is_dir = meta.is_dir();
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "item".into());
        let (files, bytes) = summarize_one(&path, is_dir, meta.len())?;
        out.push(StagedItem {
            name,
            kind: if is_dir { ItemKind::Dir } else { ItemKind::File },
            files,
            bytes,
            source: ItemSource::Direct { path: raw.clone() },
            key: format!("p:{raw}"),
        });
    }
    Ok(out)
}

fn build_selection_items(items: Vec<SelectionItem>) -> Result<Vec<StagedItem>, String> {
    let mut out = Vec::new();
    for item in items {
        if item.direct {
            let Some(path) = item.path.clone().filter(|p| !p.trim().is_empty()) else {
                return Err(format!("选择结果缺少路径：{}", top_name(&item.name)));
            };
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|e| format!("无法读取 {}: {e}", top_name(&item.name)))?;
            let is_dir = meta.is_dir();
            let name = Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| top_name(&item.name));
            let (files, bytes) = summarize_one(Path::new(&path), is_dir, meta.len())?;
            let key = format!("p:{path}");
            out.push(StagedItem {
                name,
                kind: if is_dir { ItemKind::Dir } else { ItemKind::File },
                files,
                bytes,
                source: ItemSource::Direct { path },
                key,
            });
            continue;
        }

        let name = top_name(&item.name);
        let kind = if item.kind.eq_ignore_ascii_case("dir") {
            ItemKind::Dir
        } else {
            ItemKind::File
        };
        let entries = item.entries;
        let mut files = 0u64;
        let mut bytes = 0u64;
        for e in &entries {
            if e.dir {
                continue;
            }
            if e.uri.trim().is_empty() {
                let rel = if e.rel.is_empty() {
                    name.clone()
                } else {
                    format!("{name}/{}", e.rel)
                };
                return Err(format!("条目缺少读取地址：{rel}"));
            }
            files += 1;
            bytes = bytes.saturating_add(e.size);
        }
        if files == 0 {
            return Err(format!("所选内容没有文件：{name}"));
        }
        let first_uri = entries.first().map(|e| e.uri.clone()).unwrap_or_default();
        let key = if kind == ItemKind::File {
            format!("u:{name}|{first_uri}")
        } else {
            format!("u:{name}|{}|{first_uri}", entries.len())
        };
        out.push(StagedItem {
            name,
            kind,
            files,
            bytes,
            source: ItemSource::Entries { entries },
            key,
        });
    }
    Ok(out)
}

fn lock_items(app: &AppHandle) -> std::sync::MutexGuard<'_, Vec<StagedItem>> {
    let state: &StagedState = app.state::<StagedState>().inner();
    state
        .items
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn append_unique(items: &mut Vec<StagedItem>, incoming: Vec<StagedItem>) {
    for it in incoming {
        if !items.iter().any(|e| e.key == it.key) {
            items.push(it);
        }
    }
}

/// 桌面路径暂存：校验路径并按旧规则统计每个顶层条目的文件数/字节数。
#[tauri::command]
pub async fn stage_paths(app: AppHandle, paths: Vec<String>) -> Result<StagedInfo, String> {
    let paths: Vec<String> = paths
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .collect();
    if paths.is_empty() {
        return Ok(info_from(&lock_items(&app)));
    }
    let incoming = tauri::async_runtime::spawn_blocking(move || build_direct_items(&paths))
        .await
        .map_err(|e| format!("统计失败: {e}"))??;
    let mut items = lock_items(&app);
    append_unique(&mut items, incoming);
    Ok(info_from(&items))
}

/// Android 选择结果暂存（`content://` URI 元数据或直读路径）；不复制文件。
#[tauri::command]
pub async fn stage_selection(
    app: AppHandle,
    items: Vec<SelectionItem>,
) -> Result<StagedInfo, String> {
    if items.is_empty() {
        return Ok(info_from(&lock_items(&app)));
    }
    let incoming = build_selection_items(items)?;
    let mut staged = lock_items(&app);
    append_unique(&mut staged, incoming);
    Ok(info_from(&staged))
}

/// 移除第 `index` 个待发条目（同名去重头会重新计算）。
#[tauri::command]
pub fn remove_staged(app: AppHandle, index: usize) -> Result<StagedInfo, String> {
    let mut items = lock_items(&app);
    if index >= items.len() {
        return Err("待发送条目不存在".into());
    }
    items.remove(index);
    Ok(info_from(&items))
}

/// 清空待发送条目。
#[tauri::command]
pub fn clear_staged(app: AppHandle) -> Result<StagedInfo, String> {
    let mut items = lock_items(&app);
    items.clear();
    Ok(info_from(&items))
}

/// 当前待发送摘要（页面重新加载后用于同步；正常流程通过 stage/remove/clear 返回）。
#[tauri::command]
pub fn staged_info(app: AppHandle) -> Result<StagedInfo, String> {
    Ok(info_from(&lock_items(&app)))
}

/// 由暂存状态构建发送清单：顶层同名去重、分配 id、生成 `SendItem`（来源为路径或内容 URI）。
///
/// 返回 `(root_name, items, total_bytes)`；清单与旧 `collect_entries` 结构一致：
/// 顶层文件条目 `path = head`；顶层目录条目 `path = head/rel`（目录项也写入清单，保留空目录）。
pub fn build_send_items(app: &AppHandle) -> Result<(String, Vec<SendItem>, u64), String> {
    let items = lock_items(app).clone();
    if items.is_empty() {
        return Err("没有待发送的文件".into());
    }
    let root_name = format!(
        "LanPipe-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    let mut used: HashMap<String, u32> = HashMap::new();
    let mut out: Vec<SendItem> = Vec::new();
    let mut total_bytes = 0u64;
    let mut id = 0u32;

    for it in &items {
        let prefix = head_for(&it.name, &mut used);
        match &it.source {
            ItemSource::Direct { path } => {
                let p = PathBuf::from(path);
                let meta = std::fs::symlink_metadata(&p)
                    .map_err(|e| format!("无法读取 {}: {e}", it.name))?;
                if !meta.is_dir() {
                    let size = meta.len();
                    out.push(SendItem::new(
                        ManifestEntry {
                            id,
                            path: prefix,
                            size,
                            mtime_ms: modified_ms(&meta),
                            is_dir: false,
                        },
                        Source::Path(p),
                    ));
                    total_bytes += size;
                    id += 1;
                } else {
                    for entry in walkdir::WalkDir::new(&p).follow_links(false) {
                        let entry = entry.map_err(|e| format!("遍历失败: {e}"))?;
                        if entry.path() == p {
                            continue;
                        }
                        let rel = entry
                            .path()
                            .strip_prefix(&p)
                            .map_err(|e| e.to_string())?
                            .to_string_lossy()
                            .replace('\\', "/");
                        let m = entry.metadata().map_err(|e| e.to_string())?;
                        let is_dir = m.is_dir();
                        out.push(SendItem::new(
                            ManifestEntry {
                                id,
                                path: format!("{prefix}/{rel}"),
                                size: if is_dir { 0 } else { m.len() },
                                mtime_ms: modified_ms(&m),
                                is_dir,
                            },
                            Source::Path(entry.path().to_path_buf()),
                        ));
                        if !is_dir {
                            total_bytes += m.len();
                        }
                        id += 1;
                    }
                }
            }
            ItemSource::Entries { entries } => {
                if it.kind == ItemKind::File {
                    let e = entries
                        .first()
                        .ok_or_else(|| format!("缺少文件条目: {}", it.name))?;
                    out.push(SendItem::new(
                        ManifestEntry {
                            id,
                            path: prefix,
                            size: e.size,
                            mtime_ms: e.mtime,
                            is_dir: false,
                        },
                        Source::ContentUri(e.uri.clone()),
                    ));
                    total_bytes += e.size;
                    id += 1;
                } else {
                    for e in entries {
                        let path = if e.rel.is_empty() {
                            prefix.clone()
                        } else {
                            format!("{prefix}/{}", e.rel)
                        };
                        let source = if e.dir {
                            Source::Path(PathBuf::new())
                        } else {
                            Source::ContentUri(e.uri.clone())
                        };
                        out.push(SendItem::new(
                            ManifestEntry {
                                id,
                                path,
                                size: if e.dir { 0 } else { e.size },
                                mtime_ms: e.mtime,
                                is_dir: e.dir,
                            },
                            source,
                        ));
                        if !e.dir {
                            total_bytes += e.size;
                        }
                        id += 1;
                    }
                }
            }
        }
    }

    if out.is_empty() || out.iter().all(|i| i.entry.is_dir) {
        return Err("没有可发送的文件".into());
    }
    Ok((root_name, out, total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(rel: &str, dir: bool, size: u64, uri: &str) -> SelectionEntry {
        SelectionEntry {
            rel: rel.into(),
            dir,
            size,
            mtime: 0,
            uri: uri.into(),
        }
    }

    #[test]
    fn heads_follow_collect_entries_rules() {
        let items = vec![
            StagedItem {
                name: "a".into(),
                kind: ItemKind::File,
                files: 1,
                bytes: 1,
                source: ItemSource::Direct { path: "/x/a".into() },
                key: "p:/x/a".into(),
            },
            StagedItem {
                name: "a".into(),
                kind: ItemKind::File,
                files: 1,
                bytes: 2,
                source: ItemSource::Direct { path: "/y/a".into() },
                key: "p:/y/a".into(),
            },
            StagedItem {
                name: "a".into(),
                kind: ItemKind::File,
                files: 1,
                bytes: 3,
                source: ItemSource::Direct { path: "/z/a".into() },
                key: "p:/z/a".into(),
            },
        ];
        let info = info_from(&items);
        let heads: Vec<&str> = info.items.iter().map(|i| i.head.as_str()).collect();
        assert_eq!(heads, vec!["a", "a(2)", "a(3)"]);
        assert_eq!(info.files, 3);
        assert_eq!(info.bytes, 6);
    }

    #[test]
    fn selection_entries_keep_dirs_and_validate_uri() {
        let ok = build_selection_items(vec![SelectionItem {
            name: "bigtree".into(),
            kind: "dir".into(),
            direct: false,
            path: None,
            entries: vec![
                entry("sub", true, 0, ""),
                entry("sub/a.txt", false, 3, "content://x/a"),
                entry("b.txt", false, 2, "content://x/b"),
            ],
        }])
        .unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].files, 2);
        assert_eq!(ok[0].bytes, 5);
        assert_eq!(ok[0].kind, ItemKind::Dir);

        let bad = build_selection_items(vec![SelectionItem {
            name: "broken".into(),
            kind: "dir".into(),
            direct: false,
            path: None,
            entries: vec![entry("a.txt", false, 1, "")],
        }]);
        assert!(bad.is_err());
    }
}
