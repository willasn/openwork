use std::path::{Path, PathBuf};

use base64::Engine;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::{MessageAttachment, build_workspace_roots};

pub const MAX_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_ATTACHMENTS_PER_MESSAGE: usize = 8;

fn resolve_dir(
    db: &Db,
    fallback_root: &Path,
    workspace_id: Option<&str>,
    session_id: Option<&str>,
) -> AppResult<PathBuf> {
    if let Some(id) = session_id.map(str::trim).filter(|value| !value.is_empty())
        && let Some(session) = db.get_session(id)?
        && let Some(worktree_path) = session.worktree_path.as_deref()
    {
        let root = Path::new(worktree_path);
        let dir = root.join(".openwork").join("attachments");
        if root.is_dir() {
            std::fs::create_dir_all(&dir)?;
            return Ok(dir);
        }
        return Err(AppError::msg("工作树目录不存在，无法保存附件"));
    }
    if let Some(id) = workspace_id.map(str::trim).filter(|value| !value.is_empty()) {
        let workspace = db
            .get_workspace(id)?
            .ok_or_else(|| AppError::msg("工作区不存在"))?;
        let roots = build_workspace_roots(&workspace.folders);
        let root = roots
            .first()
            .ok_or_else(|| AppError::msg("工作区文件夹不可用"))?;
        let dir = root.path.join(".openwork").join("attachments");
        std::fs::create_dir_all(&dir)?;
        return Ok(dir);
    }
    std::fs::create_dir_all(fallback_root)?;
    Ok(fallback_root.to_path_buf())
}

pub fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("附件");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    let limited: String = trimmed.chars().take(120).collect();
    if limited.is_empty() {
        "附件".to_string()
    } else {
        limited
    }
}

pub fn mime_for_name(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn ext_for_mime(mime: &str) -> Option<&'static str> {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/bmp" => Some("bmp"),
        "application/pdf" => Some("pdf"),
        "text/plain" => Some("txt"),
        _ => None,
    }
}

fn unique_target(dir: &Path, name: &str) -> PathBuf {
    let safe = sanitize_filename(name);
    let candidate = dir.join(&safe);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(&safe);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("附件");
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty());
    for index in 1..10_000 {
        let next = match ext {
            Some(ext) => format!("{stem}-{index}.{ext}"),
            None => format!("{stem}-{index}"),
        };
        let target = dir.join(next);
        if !target.exists() {
            return target;
        }
    }
    dir.join(format!("{stem}-{}.bin", crate::models::new_id()))
}

fn attachment_from_target(target: &Path, mime_hint: Option<&str>) -> MessageAttachment {
    let name = target
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("附件");
    let detected = mime_for_name(name);
    let mime = if detected == "application/octet-stream" {
        mime_hint
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(detected)
            .to_string()
    } else {
        detected.to_string()
    };
    let path = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf())
        .to_string_lossy()
        .to_string();
    MessageAttachment { mime, path }
}

pub fn import_paths(
    db: &Db,
    fallback_root: &Path,
    workspace_id: Option<&str>,
    session_id: Option<&str>,
    paths: &[String],
) -> AppResult<Vec<MessageAttachment>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    if paths.len() > MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(AppError::msg(format!(
            "单条消息最多添加 {MAX_ATTACHMENTS_PER_MESSAGE} 个附件"
        )));
    }
    let dir = resolve_dir(db, fallback_root, workspace_id, session_id)?;
    let mut out = Vec::new();
    for raw in paths {
        let src = Path::new(raw.trim());
        let meta = std::fs::metadata(src)
            .map_err(|_| AppError::msg(format!("无法读取文件：{raw}")))?;
        if !meta.is_file() {
            return Err(AppError::msg(format!("不是文件：{raw}")));
        }
        if meta.len() > MAX_ATTACHMENT_BYTES {
            return Err(AppError::msg(format!(
                "文件过大（超过 {} MB）：{raw}",
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            )));
        }
        let name = src
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("附件");
        let target = unique_target(&dir, name);
        std::fs::copy(src, &target)?;
        out.push(attachment_from_target(&target, None));
    }
    Ok(out)
}

pub fn save_base64(
    db: &Db,
    fallback_root: &Path,
    workspace_id: Option<&str>,
    session_id: Option<&str>,
    filename: &str,
    data_base64: &str,
    mime_hint: Option<&str>,
) -> AppResult<MessageAttachment> {
    let raw = data_base64.trim();
    let (url_mime, payload) = match raw.strip_prefix("data:") {
        Some(rest) => match rest.split_once(',') {
            Some((header, body)) => {
                let mime = header.split(';').next().map(str::trim).filter(|value| !value.is_empty());
                (mime, body)
            }
            None => return Err(AppError::msg("附件数据格式无效")),
        },
        None => (None, raw),
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|_| AppError::msg("附件数据解码失败"))?;
    if bytes.is_empty() {
        return Err(AppError::msg("附件内容为空"));
    }
    if bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
        return Err(AppError::msg(format!(
            "附件过大（上限 {} MB）",
            MAX_ATTACHMENT_BYTES / (1024 * 1024)
        )));
    }
    let mime = mime_hint
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or(url_mime);
    let mut name = sanitize_filename(filename);
    if Path::new(&name).extension().is_none()
        && let Some(ext) = ext_for_mime(mime.unwrap_or(""))
    {
        name = format!("{name}.{ext}");
    }
    let dir = resolve_dir(db, fallback_root, workspace_id, session_id)?;
    let target = unique_target(&dir, &name);
    std::fs::write(&target, bytes)?;
    Ok(attachment_from_target(&target, mime))
}

pub fn preview_data_url(path: &str) -> AppResult<Option<String>> {
    let path = Path::new(path.trim());
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return Ok(None);
    };
    if crate::preview::kind_for(name) != "image" {
        return Ok(None);
    }
    let content = crate::preview::build(path, name).map_err(AppError::msg)?;
    Ok(content.data_url)
}

pub fn validate_for_message(attachments: &[MessageAttachment]) -> AppResult<()> {
    if attachments.len() > MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(AppError::msg(format!(
            "单条消息最多添加 {MAX_ATTACHMENTS_PER_MESSAGE} 个附件"
        )));
    }
    for attachment in attachments {
        let path = Path::new(attachment.path.trim());
        let meta = std::fs::metadata(path)
            .map_err(|_| AppError::msg("附件不存在或已被移动，请重新添加"))?;
        if !meta.is_file() {
            return Err(AppError::msg("附件不是有效文件"));
        }
        if meta.len() > MAX_ATTACHMENT_BYTES {
            return Err(AppError::msg(format!(
                "附件过大（上限 {} MB）",
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_and_mime_detection() {
        assert_eq!(sanitize_filename("a/b\\c:d?.png"), "c_d_.png");
        assert_eq!(sanitize_filename("  ...  "), "附件");
        assert_eq!(mime_for_name("photo.PNG"), "image/png");
        assert_eq!(mime_for_name("report.docx"), "application/vnd.openxmlformats-officedocument.wordprocessingml.document");
        assert_eq!(mime_for_name("data.bin"), "application/octet-stream");
    }

    #[test]
    fn save_base64_writes_unique_files() {
        let dir = std::env::temp_dir().join(format!("openwork-att-{}", crate::models::new_id()));
        let db = Db::open(&dir.join("test.sqlite3")).unwrap();
        let root = dir.join("fallback");
        let first = save_base64(&db, &root, None, None, "note.txt", "aGVsbG8=", Some("text/plain")).unwrap();
        let second = save_base64(&db, &root, None, None, "note.txt", "d29ybGQ=", Some("text/plain")).unwrap();
        assert_ne!(first.path, second.path);
        assert_eq!(first.mime, "text/plain");
        assert_eq!(std::fs::read_to_string(&first.path).unwrap(), "hello");
        assert_eq!(std::fs::read_to_string(&second.path).unwrap(), "world");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
