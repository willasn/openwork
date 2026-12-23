use std::collections::HashSet;
use std::path::{Path, PathBuf};

use similar::{ChangeTag, TextDiff};

use crate::db::Db;
use crate::models::{DiffHunk, DiffLine, FileChangeRecord, WorkspaceRoot};

const DIFF_CONTEXT_LINES: usize = 3;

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

fn split_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn hunk_span(
    first: &similar::DiffOp,
    last: &similar::DiffOp,
    old_len: usize,
    new_len: usize,
) -> (usize, usize, usize, usize) {
    (
        first.old_range().start.min(old_len),
        last.old_range().end.min(old_len),
        first.new_range().start.min(new_len),
        last.new_range().end.min(new_len),
    )
}

fn hunk_id(old_lines: &[&str], new_lines: &[&str], span: (usize, usize, usize, usize)) -> String {
    let (old_start, old_end, new_start, new_end) = span;
    let content = format!(
        "{}\u{1f}{}",
        old_lines[old_start..old_end].concat(),
        new_lines[new_start..new_end].concat()
    );
    sha1_hex(content.as_bytes())
}

fn line_no(index: usize) -> Option<u32> {
    u32::try_from(index + 1).ok()
}

pub fn build_diff(old: &str, new: &str) -> Vec<DiffHunk> {
    if old == new {
        return Vec::new();
    }
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    let diff = TextDiff::from_lines(old, new);
    let mut hunks = Vec::new();
    for group in diff.grouped_ops(DIFF_CONTEXT_LINES) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let (old_start, old_end, new_start, new_end) =
            hunk_span(first, last, old_lines.len(), new_lines.len());
        let mut lines = Vec::new();
        for op in &group {
            let mut old_index = op.old_range().start;
            let mut new_index = op.new_range().start;
            for change in diff.iter_changes(op) {
                let text = change.value().to_string();
                match change.tag() {
                    ChangeTag::Equal => {
                        lines.push(DiffLine {
                            kind: "equal".to_string(),
                            old_line: line_no(old_index),
                            new_line: line_no(new_index),
                            text,
                        });
                        old_index += 1;
                        new_index += 1;
                    }
                    ChangeTag::Delete => {
                        lines.push(DiffLine {
                            kind: "delete".to_string(),
                            old_line: line_no(old_index),
                            new_line: None,
                            text,
                        });
                        old_index += 1;
                    }
                    ChangeTag::Insert => {
                        lines.push(DiffLine {
                            kind: "insert".to_string(),
                            old_line: None,
                            new_line: line_no(new_index),
                            text,
                        });
                        new_index += 1;
                    }
                }
            }
        }
        hunks.push(DiffHunk {
            id: hunk_id(&old_lines, &new_lines, (old_start, old_end, new_start, new_end)),
            old_start: old_start as u32 + 1,
            old_lines: (old_end - old_start) as u32,
            new_start: new_start as u32 + 1,
            new_lines: (new_end - new_start) as u32,
            lines,
        });
    }
    hunks
}

pub fn diff_counts(old: &str, new: &str) -> (u32, u32) {
    let mut added = 0u32;
    let mut removed = 0u32;
    for hunk in build_diff(old, new) {
        for line in hunk.lines {
            match line.kind.as_str() {
                "insert" => added += 1,
                "delete" => removed += 1,
                _ => {}
            }
        }
    }
    (added, removed)
}

pub fn revert_hunk(current: &str, baseline: &str, target_id: &str) -> Result<String, String> {
    if current == baseline {
        return Err("没有需要回退的修改".to_string());
    }
    let old_lines = split_lines(baseline);
    let new_lines = split_lines(current);
    let diff = TextDiff::from_lines(baseline, current);
    for group in diff.grouped_ops(DIFF_CONTEXT_LINES) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let span = hunk_span(first, last, old_lines.len(), new_lines.len());
        let (old_start, old_end, new_start, new_end) = span;
        if hunk_id(&old_lines, &new_lines, span) != target_id {
            continue;
        }
        let mut out = Vec::with_capacity(new_lines.len() + old_end - old_start);
        out.extend_from_slice(&new_lines[..new_start]);
        out.extend_from_slice(&old_lines[old_start..old_end]);
        out.extend_from_slice(&new_lines[new_end..]);
        return Ok(out.concat());
    }
    Err("文件内容已发生变化，请刷新后重试".to_string())
}

pub fn baseline_text(record: &FileChangeRecord) -> Result<String, String> {
    if !record.baseline_exists {
        return Ok(String::new());
    }
    let Some(snapshot_path) = record.snapshot_path.as_deref() else {
        return Err("未找到文件快照".to_string());
    };
    if snapshot_path == SKIPPED_SNAPSHOT {
        return Err("该文件未保留快照，无法查看差异".to_string());
    }
    crate::mcp::read_text_file(Path::new(snapshot_path))
        .ok_or_else(|| "读取文件快照失败".to_string())
}

pub fn current_text(record: &FileChangeRecord, roots: &[WorkspaceRoot]) -> Result<String, String> {
    let (target, _) = crate::mcp::resolve_for_write_in(roots, &record.path)?;
    if !target.is_file() {
        return Ok(String::new());
    }
    crate::mcp::read_text_file(&target).ok_or_else(|| "无法以文本方式读取该文件".to_string())
}

pub fn diff_for(record: &FileChangeRecord, roots: &[WorkspaceRoot]) -> Result<Vec<DiffHunk>, String> {
    let baseline = baseline_text(record)?;
    let current = current_text(record, roots)?;
    Ok(build_diff(&baseline, &current))
}

/// Reverts one hunk on disk. `Ok(None)` means the file matches its baseline
/// again and the caller should drop the change record.
pub fn revert_hunk_on_disk(
    record: &FileChangeRecord,
    roots: &[WorkspaceRoot],
    hunk_id: &str,
) -> Result<Option<(u32, u32)>, String> {
    if !record.reversible() {
        return Err("该文件修改不可回退（快照已跳过或已过期）".to_string());
    }
    let baseline = baseline_text(record)?;
    let current = current_text(record, roots)?;
    let reverted = revert_hunk(&current, &baseline, hunk_id)?;
    if reverted == baseline {
        revert(record, roots)?;
        return Ok(None);
    }
    let (target, _) = crate::mcp::resolve_for_write_in(roots, &record.path)?;
    atomic_write(&target, reverted.as_bytes())
        .map_err(|error| format!("回退修改失败：{error}"))?;
    Ok(Some(diff_counts(&baseline, &reverted)))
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

    fn numbered_lines(count: usize) -> String {
        (1..=count).map(|index| format!("line {index}\n")).collect()
    }

    #[test]
    fn diff_groups_far_changes_and_reverts_each_hunk() {
        let baseline = numbered_lines(20);
        let mut changed: Vec<String> = (1..=20).map(|index| format!("line {index}\n")).collect();
        changed[1] = "line 2 edited\n".to_string();
        changed[17] = "line 18 edited\n".to_string();
        let current = changed.concat();

        let hunks = build_diff(&baseline, &current);
        assert_eq!(hunks.len(), 2, "far apart changes should be separate hunks");
        assert_eq!(diff_counts(&baseline, &current), (2, 2));
        assert!(hunks[0]
            .lines
            .iter()
            .any(|line| line.kind == "delete" && line.text == "line 2\n" && line.new_line.is_none()));
        assert!(hunks[0]
            .lines
            .iter()
            .any(|line| line.kind == "insert" && line.text == "line 2 edited\n" && line.old_line.is_none()));

        let after_first = revert_hunk(&current, &baseline, &hunks[0].id).unwrap();
        assert!(after_first.contains("line 2\n"));
        assert!(after_first.contains("line 18 edited\n"));
        let remaining = build_diff(&baseline, &after_first);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, hunks[1].id);

        let restored = revert_hunk(&after_first, &baseline, &remaining[0].id).unwrap();
        assert_eq!(restored, baseline);
    }

    #[test]
    fn revert_hunk_handles_insertions_and_deletions() {
        let baseline = "alpha\nbeta\n";
        let appended = "alpha\nbeta\ngamma\n";
        let hunks = build_diff(baseline, appended);
        assert_eq!(hunks.len(), 1);
        assert_eq!(revert_hunk(appended, baseline, &hunks[0].id).unwrap(), baseline);

        let created = build_diff("", appended);
        assert_eq!(created[0].old_start, 1);
        assert_eq!(revert_hunk(appended, "", &created[0].id).unwrap(), "");

        let removed = build_diff(baseline, "");
        assert_eq!(revert_hunk("", baseline, &removed[0].id).unwrap(), baseline);
    }

    #[test]
    fn revert_hunk_rejects_stale_or_missing_id() {
        let baseline = "a\nb\nc\n";
        let current = "a\nB\nc\n";
        assert!(revert_hunk(baseline, baseline, "missing").unwrap_err().contains("没有需要回退的修改"));
        let edited = "a\nX\nc\n";
        let stale = build_diff(baseline, current)[0].id.clone();
        assert!(revert_hunk(edited, baseline, &stale)
            .unwrap_err()
            .contains("刷新"));
    }

    #[test]
    fn revert_hunk_on_disk_edits_file_and_restores_baseline() {
        let dir = std::env::temp_dir().join(format!("openwork-hunk-test-{}", crate::models::new_id()));
        let ws = dir.join("ws");
        let snap_root = dir.join("snapshots");
        std::fs::create_dir_all(&ws).unwrap();
        let target = ws.join("notes.txt");
        let baseline = numbered_lines(20);
        std::fs::write(&target, &baseline).unwrap();
        let captured = capture(&snap_root, "task-1", "notes.txt", &target);
        let record = FileChangeRecord {
            path: "notes.txt".to_string(),
            added: 1,
            removed: 1,
            deleted: false,
            baseline_exists: captured.baseline_exists,
            snapshot_path: captured.snapshot_path.clone(),
        };
        let mut edited: Vec<String> = (1..=20).map(|index| format!("line {index}\n")).collect();
        edited[1] = "line 2 edited\n".to_string();
        edited[17] = "line 18 edited\n".to_string();
        std::fs::write(&target, edited.concat()).unwrap();
        let roots = vec![WorkspaceRoot {
            label: "ws".to_string(),
            path: ws.canonicalize().unwrap(),
        }];

        let hunks = diff_for(&record, &roots).unwrap();
        assert_eq!(hunks.len(), 2);
        assert_eq!(revert_hunk_on_disk(&record, &roots, &hunks[0].id).unwrap(), Some((1, 1)));
        let on_disk = std::fs::read_to_string(&target).unwrap();
        assert!(on_disk.contains("line 2\n"));
        assert!(on_disk.contains("line 18 edited\n"));

        let remaining = diff_for(&record, &roots).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, hunks[1].id);
        assert_eq!(revert_hunk_on_disk(&record, &roots, &remaining[0].id).unwrap(), None);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), baseline);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revert_hunk_on_disk_removes_created_file_and_restores_deleted_file() {
        let dir = std::env::temp_dir().join(format!("openwork-hunk-file-test-{}", crate::models::new_id()));
        let ws = dir.join("ws");
        let snap_root = dir.join("snapshots");
        std::fs::create_dir_all(&ws).unwrap();
        let roots = vec![WorkspaceRoot {
            label: "ws".to_string(),
            path: ws.canonicalize().unwrap(),
        }];

        let created = ws.join("new.txt");
        std::fs::write(&created, "fresh\ncontent\n").unwrap();
        let created_record = FileChangeRecord {
            path: "new.txt".to_string(),
            added: 2,
            removed: 0,
            deleted: false,
            baseline_exists: false,
            snapshot_path: None,
        };
        let hunks = diff_for(&created_record, &roots).unwrap();
        assert_eq!(revert_hunk_on_disk(&created_record, &roots, &hunks[0].id).unwrap(), None);
        assert!(!created.exists());

        let original = ws.join("victim.txt");
        std::fs::write(&original, "line1\nline2\n").unwrap();
        let captured = capture(&snap_root, "task-2", "victim.txt", &original);
        let deleted_record = FileChangeRecord {
            path: "victim.txt".to_string(),
            added: 0,
            removed: 2,
            deleted: true,
            baseline_exists: captured.baseline_exists,
            snapshot_path: captured.snapshot_path.clone(),
        };
        std::fs::remove_file(&original).unwrap();
        let hunks = diff_for(&deleted_record, &roots).unwrap();
        assert_eq!(hunks.len(), 1);
        assert_eq!(revert_hunk_on_disk(&deleted_record, &roots, &hunks[0].id).unwrap(), None);
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "line1\nline2\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
