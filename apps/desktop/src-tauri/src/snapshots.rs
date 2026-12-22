use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::db::Db;
use crate::models::{FileChangeRecord, WorkspaceRoot};

pub const SKIPPED_SNAPSHOT: &str = "skipped";
pub const MAX_SNAPSHOT_BYTES: u64 = 2 * 1024 * 1024;
const SNAPSHOT_KEEP_TASKS: usize = 50;
const SNAPSHOT_KEEP_DAYS: i64 = 7;

pub struct CapturedSnapshot {
    pub baseline_exists: bool,
    pub snapshot_path: Option<String>,
    pub original_text: Option<String>,
}

pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (index, word) in w.iter_mut().take(16).enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([
                chunk[offset],
                chunk[offset + 1],
                chunk[offset + 2],
                chunk[offset + 3],
            ]);
        }
        for index in 16..80 {
            w[index] = (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16])
                .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (index, word) in w.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

pub fn snapshot_file_path(root: &Path, task_id: &str, display_path: &str) -> PathBuf {
    root.join(task_id).join(sha1_hex(display_path.as_bytes()))
}

fn decode_text(bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Some(text.to_string());
    }
    let (decoded, _, had_errors) = encoding_rs::GBK.decode(bytes);
    if had_errors {
        None
    } else {
        Some(decoded.into_owned())
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "缺少父目录"))?;
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let temp = parent.join(format!(
        ".{name}.openwork-tmp-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&temp, bytes)?;
    match std::fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(error)
        }
    }
}

pub fn capture(root: &Path, task_id: &str, display_path: &str, target: &Path) -> CapturedSnapshot {
    let skipped = CapturedSnapshot {
        baseline_exists: true,
        snapshot_path: Some(SKIPPED_SNAPSHOT.to_string()),
        original_text: None,
    };
    if !target.exists() {
        return CapturedSnapshot {
            baseline_exists: false,
            snapshot_path: None,
            original_text: None,
        };
    }
    if target.is_dir() {
        return skipped;
    }
    let Ok(meta) = std::fs::metadata(target) else {
        return skipped;
    };
    if meta.len() > MAX_SNAPSHOT_BYTES {
        return skipped;
    }
    let Ok(bytes) = std::fs::read(target) else {
        return skipped;
    };
    let Some(text) = decode_text(&bytes) else {
        return skipped;
    };
    let snapshot_path = snapshot_file_path(root, task_id, display_path);
    if let Some(parent) = snapshot_path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return skipped;
    }
    if std::fs::write(&snapshot_path, &bytes).is_err() {
        return skipped;
    }
    CapturedSnapshot {
        baseline_exists: true,
        snapshot_path: Some(snapshot_path.to_string_lossy().to_string()),
        original_text: Some(text),
    }
}

pub fn revert(record: &FileChangeRecord, roots: &[WorkspaceRoot]) -> Result<(), String> {
    if !record.reversible() {
        return Err("该文件修改不可还原（快照已跳过或已过期）".to_string());
    }
    let (target, _) = crate::mcp::resolve_for_write_in(roots, &record.path)?;
    if !record.baseline_exists {
        if target.exists() {
            if target.is_dir() {
                std::fs::remove_dir(&target).map_err(|error| format!("无法删除目录：{error}"))?;
            } else {
                std::fs::remove_file(&target).map_err(|error| format!("无法删除文件：{error}"))?;
            }
        }
        return Ok(());
    }
    let Some(snapshot_path) = record.snapshot_path.as_deref() else {
        return Err("未找到文件快照".to_string());
    };
    let bytes = std::fs::read(snapshot_path).map_err(|error| format!("读取快照失败：{error}"))?;
    atomic_write(&target, &bytes).map_err(|error| format!("还原文件失败：{error}"))
}

pub fn remove_task_snapshots(root: &Path, task_ids: &[String]) {
    for task_id in task_ids {
        let dir = root.join(task_id);
        if dir.exists() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub fn cleanup(root: &Path, db: &Db) {
    let Ok(activity) = db.file_change_task_activity() else {
        return;
    };
    let cutoff = chrono::Utc::now() - chrono::Duration::days(SNAPSHOT_KEEP_DAYS);
    let mut keep: HashSet<String> = HashSet::new();
    for (index, (task_id, updated_at)) in activity.iter().enumerate() {
        if index >= SNAPSHOT_KEEP_TASKS {
            continue;
        }
        let fresh = chrono::DateTime::parse_from_rfc3339(updated_at)
            .map(|time| time.with_timezone(&chrono::Utc) >= cutoff)
            .unwrap_or(false);
        if fresh {
            keep.insert(task_id.clone());
        }
    }
    let known: HashSet<&str> = activity.iter().map(|(task_id, _)| task_id.as_str()).collect();
    for (task_id, _) in &activity {
        if keep.contains(task_id) {
            continue;
        }
        let dir = root.join(task_id);
        if dir.exists() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = db.mark_task_snapshot_skipped(task_id);
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !known.contains(name.as_str()) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{FileChangeRecord, WorkspaceRoot};

    #[test]
    fn sha1_matches_known_vectors() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1_hex(b"The quick brown fox jumps over the lazy dog"),
            "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
        );
    }

    #[test]
    fn capture_and_revert_restores_original_content() {
        let dir = std::env::temp_dir().join(format!("openwork-snap-test-{}", crate::models::new_id()));
        let ws = dir.join("ws");
        let snap_root = dir.join("snapshots");
        std::fs::create_dir_all(&ws).unwrap();
        let target = ws.join("notes.txt");
        std::fs::write(&target, "原始内容\r\n第二行\r\n").unwrap();
        let captured = capture(&snap_root, "task-1", "notes.txt", &target);
        assert!(captured.baseline_exists);
        assert!(captured.reversible_for_test());
        let record = FileChangeRecord {
            path: "notes.txt".to_string(),
            added: 1,
            removed: 0,
            deleted: false,
            baseline_exists: captured.baseline_exists,
            snapshot_path: captured.snapshot_path.clone(),
        };
        std::fs::write(&target, "被改坏了").unwrap();
        let roots = vec![WorkspaceRoot {
            label: "ws".to_string(),
            path: ws.canonicalize().unwrap(),
        }];
        revert(&record, &roots).unwrap();
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "原始内容\r\n第二行\r\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    impl CapturedSnapshot {
        fn reversible_for_test(&self) -> bool {
            self.snapshot_path.as_deref() != Some(SKIPPED_SNAPSHOT)
        }
    }
}
