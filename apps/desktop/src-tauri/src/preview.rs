use std::path::Path;

use base64::Engine;
use calamine::Reader;

use crate::models::PreviewSheet;

const MAX_TEXT_CHARS: usize = 300_000;
const MAX_DOC_CHARS: usize = 40_000;
const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: u64 = 20 * 1024 * 1024;
const MAX_SHEET_ROWS: usize = 200;
const MAX_SHEET_COLS: usize = 30;

pub struct PreviewContent {
    pub kind: String,
    pub text: Option<String>,
    pub data_url: Option<String>,
    pub sheets: Option<Vec<PreviewSheet>>,
    pub truncated: bool,
}

fn extension_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn kind_for(name: &str) -> String {
    let ext = extension_of(name);
    let kind = match ext.as_str() {
        "md" | "markdown" => "markdown",
        "txt" | "log" | "rst" | "json" | "xml" | "yml" | "yaml" | "toml" | "js" | "jsx" | "ts"
        | "tsx" | "py" | "rs" | "go" | "sh" | "bash" | "css" | "sql" | "java" | "c" | "cpp"
        | "h" => "text",
        "csv" | "tsv" => "csv",
        "html" | "htm" => "html",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => "image",
        "pdf" => "pdf",
        "docx" => "docx",
        "xlsx" | "xls" | "xlsm" | "ods" => "xlsx",
        "pptx" => "pptx",
        "mp4" | "webm" | "mov" | "m4v" => "video",
        _ => "unsupported",
    };
    kind.to_string()
}

fn image_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn read_document(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|error| format!("读取文件信息失败：{error}"))?;
    if meta.len() > limit {
        return Err("文档过大，暂不支持预览，请用系统程序打开".to_string());
    }
    std::fs::read(path).map_err(|error| format!("读取文件失败：{error}"))
}

fn read_text_limited(path: &Path, max_chars: usize) -> Result<(String, bool), String> {
    let meta = std::fs::metadata(path).map_err(|error| format!("读取文件信息失败：{error}"))?;
    if meta.len() > MAX_DOCUMENT_BYTES {
        return Err("文件过大，暂不支持预览，请用系统程序打开".to_string());
    }
    let content =
        crate::mcp::read_text_file(path).ok_or_else(|| "无法读取文本内容（仅支持 UTF-8/GBK）".to_string())?;
    if content.chars().count() > max_chars {
        Ok((content.chars().take(max_chars).collect(), true))
    } else {
        Ok((content, false))
    }
}

fn pdf_preview(bytes: &[u8]) -> Result<(String, bool), String> {
    let document =
        lopdf::Document::load_mem(bytes).map_err(|error| format!("无法解析 PDF：{error}"))?;
    let total = document.get_pages().len();
    if total == 0 {
        return Ok(("PDF 中没有页面".to_string(), false));
    }
    let mut out = format!("共 {total} 页\n\n");
    let mut truncated = false;
    let mut any_text = false;
    for page_no in 1..=total as u32 {
        let chunks = document.extract_text_chunks(&[page_no]);
        let mut page_text = String::new();
        for chunk in chunks {
            if let Ok(text) = chunk {
                page_text.push_str(&text);
            }
        }
        let page_text = page_text.trim();
        if !page_text.is_empty() {
            any_text = true;
        }
        let block = if page_text.is_empty() {
            format!("── 第 {page_no} 页 ──\n（本页没有可提取的文本）")
        } else {
            format!("── 第 {page_no} 页 ──\n{page_text}")
        };
        if out.chars().count() + block.chars().count() > MAX_DOC_CHARS {
            truncated = true;
            break;
        }
        if page_no > 1 {
            out.push_str("\n\n");
        }
        out.push_str(&block);
    }
    if !any_text {
        out.push_str("\n\n没有可提取的文本，可能为扫描件，请用系统程序打开。");
    }
    Ok((out, truncated))
}

fn xlsx_preview(bytes: &[u8]) -> Result<(Vec<PreviewSheet>, bool), String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut workbook = calamine::open_workbook_auto_from_rs(cursor)
        .map_err(|error| format!("无法解析 XLSX：{error}"))?;
    let names = workbook.sheet_names();
    let mut sheets = Vec::new();
    let mut truncated = false;
    for name in names {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| format!("读取工作表失败：{error}"))?;
        let (total_rows, total_cols) = range.get_size();
        if total_rows > MAX_SHEET_ROWS || total_cols > MAX_SHEET_COLS {
            truncated = true;
        }
        let mut rows = Vec::new();
        for row in range.rows().take(MAX_SHEET_ROWS) {
            let mut cells: Vec<String> = row
                .iter()
                .take(MAX_SHEET_COLS)
                .map(|cell| match cell {
                    calamine::Data::Empty => String::new(),
                    other => other.to_string(),
                })
                .collect();
            while cells.last().map(|value| value.is_empty()).unwrap_or(false) {
                cells.pop();
            }
            rows.push(cells);
        }
        while rows.last().map(|row| row.is_empty()).unwrap_or(false) {
            rows.pop();
        }
        sheets.push(PreviewSheet {
            name,
            rows,
            total_rows,
            total_cols,
        });
    }
    Ok((sheets, truncated))
}

pub fn build(path: &Path, name: &str) -> Result<PreviewContent, String> {
    let kind = kind_for(name);
    match kind.as_str() {
        "video" => Ok(PreviewContent {
            kind,
            text: None,
            data_url: None,
            sheets: None,
            truncated: false,
        }),
        "image" => {
            let ext = extension_of(name);
            let mime = image_mime(&ext)
                .ok_or_else(|| "暂不支持该图片格式预览".to_string())?;
            let bytes = read_document(path, MAX_IMAGE_BYTES)?;
            if bytes.is_empty() {
                return Err("图片文件为空".to_string());
            }
            let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
            Ok(PreviewContent {
                kind,
                text: None,
                data_url: Some(format!("data:{mime};base64,{data}")),
                sheets: None,
                truncated: false,
            })
        }
        "html" => {
            let (text, truncated) = read_text_limited(path, MAX_TEXT_CHARS)?;
            Ok(PreviewContent {
                kind,
                text: Some(text),
                data_url: None,
                sheets: None,
                truncated,
            })
        }
        "markdown" | "text" | "csv" => {
            let (text, truncated) = read_text_limited(path, MAX_TEXT_CHARS)?;
            Ok(PreviewContent {
                kind,
                text: Some(text),
                data_url: None,
                sheets: None,
                truncated,
            })
        }
        "pdf" => {
            let bytes = read_document(path, MAX_DOCUMENT_BYTES)?;
            let (text, truncated) = pdf_preview(&bytes)?;
            Ok(PreviewContent {
                kind,
                text: Some(text),
                data_url: None,
                sheets: None,
                truncated,
            })
        }
        "docx" => {
            let bytes = read_document(path, MAX_DOCUMENT_BYTES)?;
            let text = crate::mcp::extract_docx_summary(&bytes)?;
            let truncated = text.contains("内容已截断");
            Ok(PreviewContent {
                kind,
                text: Some(text),
                data_url: None,
                sheets: None,
                truncated,
            })
        }
        "pptx" => {
            let bytes = read_document(path, MAX_DOCUMENT_BYTES)?;
            let text = crate::mcp::extract_pptx_summary(&bytes)?;
            let truncated = text.contains("内容已截断");
            Ok(PreviewContent {
                kind,
                text: Some(text),
                data_url: None,
                sheets: None,
                truncated,
            })
        }
        "xlsx" => {
            let bytes = read_document(path, MAX_DOCUMENT_BYTES)?;
            let (sheets, truncated) = xlsx_preview(&bytes)?;
            Ok(PreviewContent {
                kind,
                text: None,
                data_url: None,
                sheets: Some(sheets),
                truncated,
            })
        }
        _ => Ok(PreviewContent {
            kind,
            text: None,
            data_url: None,
            sheets: None,
            truncated: false,
        }),
    }
}

pub struct RenderedPreview {
    pub summary: String,
    pub images: Vec<std::path::PathBuf>,
}

fn libreoffice_program() -> Option<std::path::PathBuf> {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Program Files\LibreOffice\program\soffice.exe",
            r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
            "soffice.exe",
            "soffice",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/Applications/LibreOffice.app/Contents/MacOS/soffice",
            "soffice",
            "libreoffice",
        ]
    } else {
        &["libreoffice", "soffice"]
    };
    for candidate in candidates {
        let direct = candidate.contains('/')
            || candidate.contains('\\')
            || candidate.contains(std::path::MAIN_SEPARATOR);
        if direct {
            if std::path::Path::new(candidate).is_file() {
                return Some(std::path::PathBuf::from(candidate));
            }
            continue;
        }
        let ok = std::process::Command::new(candidate)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        if ok {
            return Some(std::path::PathBuf::from(candidate));
        }
    }
    None
}

fn convert_office_to_pdf(path: &Path, out_dir: &Path) -> Result<std::path::PathBuf, String> {
    let soffice = libreoffice_program().ok_or_else(|| "未安装 LibreOffice".to_string())?;
    let mut command = std::process::Command::new(&soffice);
    command
        .args(["--headless", "--convert-to", "pdf", "--outdir"])
        .arg(out_dir)
        .arg(path)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|error| format!("调用 LibreOffice 失败：{error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "LibreOffice 转换失败".to_string()
        } else {
            format!("LibreOffice 转换失败：{detail}")
        });
    }
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("preview");
    let pdf = out_dir.join(format!("{stem}.pdf"));
    if pdf.is_file() {
        Ok(pdf)
    } else {
        Err("LibreOffice 未生成 PDF 文件".to_string())
    }
}

fn render_pdf_pages(
    pdf: &Path,
    out_dir: &Path,
    limit: usize,
) -> Result<Vec<std::path::PathBuf>, String> {
    let program = crate::runtime::python_program().ok_or_else(|| "未检测到 Python".to_string())?;
    let script = r#"import sys, json, os, site
sys.path.extend(site.getsitepackages())
try:
    import fitz
except Exception:
    print(json.dumps({"ok": False, "error": "未安装 pymupdf"}))
    sys.exit(0)
pdf_path, out_dir, limit = sys.argv[1], sys.argv[2], max(1, int(sys.argv[3]))
doc = fitz.open(pdf_path)
images = []
for i in range(min(limit, len(doc))):
    pix = doc[i].get_pixmap(dpi=110)
    target = os.path.join(out_dir, "page-%d.png" % (i + 1))
    pix.save(target)
    images.append(target)
print(json.dumps({"ok": True, "total": len(doc), "images": images}))"#;
    let mut command = std::process::Command::new(program);
    command
        .args(["-c", script])
        .arg(pdf)
        .arg(out_dir)
        .arg(limit.to_string())
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|error| format!("启动 Python 渲染失败：{error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let value: serde_json::Value = serde_json::from_str(last).map_err(|_| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            "页图渲染输出解析失败".to_string()
        } else {
            format!("页图渲染失败：{}", detail.chars().take(240).collect::<String>())
        }
    })?;
    if !value
        .get("ok")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        let reason = value
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("未知错误");
        return Err(reason.to_string());
    }
    let mut paths = Vec::new();
    if let Some(items) = value.get("images").and_then(serde_json::Value::as_array) {
        for item in items {
            if let Some(path) = item.as_str() {
                let path = std::path::PathBuf::from(path);
                if path.is_file() {
                    paths.push(path);
                }
            }
        }
    }
    if paths.is_empty() {
        return Err("未生成页图".to_string());
    }
    Ok(paths)
}

fn format_sheets(sheets: &[PreviewSheet]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for sheet in sheets {
        lines.push(format!(
            "工作表「{}」：{} 行 × {} 列",
            sheet.name, sheet.total_rows, sheet.total_cols
        ));
        for row in sheet.rows.iter().take(10) {
            lines.push(format!("  {}", row.join("\t")));
        }
        if sheet.rows.len() > 10 || sheet.total_rows > 10 {
            lines.push("  …（仅显示前 10 行）".to_string());
        }
    }
    lines.join("\n")
}

fn attach_rendered_pdf(
    pdf: &Path,
    label: &str,
    out_dir: &Path,
    limit: usize,
    summary: &mut String,
    images: &mut Vec<std::path::PathBuf>,
) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|error| format!("创建预览目录失败：{error}"))?;
    match render_pdf_pages(pdf, out_dir, limit) {
        Ok(found) => {
            summary.push_str(&format!(
                "\n{label}已渲染前 {} 页（110 DPI，作为图片附件返回，请核对版式、分页与内容遮挡）。",
                found.len()
            ));
            images.extend(found);
        }
        Err(error) => {
            summary.push_str(&format!(
                "\n{label}未生成页图：{error}。可在 设置 → 运行环境 点击「一键安装 Office 库」（需要 pymupdf），再重试。"
            ));
        }
    }
    Ok(())
}

/// Re-reads an artifact for self-checking: structure summary plus rendered page images when available.
pub fn render(
    path: &Path,
    name: &str,
    pages: usize,
    render_pages: bool,
    out_dir: &Path,
) -> Result<RenderedPreview, String> {
    let kind = kind_for(name);
    let size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let limit = pages.clamp(1, 5);
    let mut summary = String::new();
    let mut images: Vec<std::path::PathBuf> = Vec::new();
    let describe_size = |size: u64| -> String {
        if size >= 1024 * 1024 {
            format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
        } else if size >= 1024 {
            format!("{:.1} KB", size as f64 / 1024.0)
        } else {
            format!("{size} B")
        }
    };

    match kind.as_str() {
        "pdf" => {
            let content = build(path, name)?;
            let text = content.text.unwrap_or_default();
            let first_line = text.lines().next().unwrap_or("").trim().to_string();
            summary.push_str(&format!(
                "PDF 产物：{name}（{}）\n{first_line}\n",
                describe_size(size)
            ));
            if text.chars().count() > 1600 {
                let snippet: String = text.chars().take(1600).collect();
                summary.push_str(&format!("文本摘要：\n{snippet}\n…（后续文本省略）\n"));
            } else if !text.trim().is_empty() {
                summary.push_str(&format!("文本摘要：\n{text}\n"));
            }
            if render_pages {
                attach_rendered_pdf(path, "PDF ", out_dir, limit, &mut summary, &mut images)?;
            } else {
                summary
                    .push_str("\n（当前模型未开启视觉能力，未渲染页图；仅返回文本与结构摘要。）");
            }
        }
        "docx" | "pptx" | "xlsx" => {
            let content = build(path, name)?;
            let structure = match kind.as_str() {
                "docx" | "pptx" => content.text.unwrap_or_default(),
                _ => format_sheets(content.sheets.as_deref().unwrap_or(&[])),
            };
            summary.push_str(&format!(
                "{} 产物：{name}（{}）\n{structure}",
                kind.to_ascii_uppercase(),
                describe_size(size)
            ));
            if render_pages {
                std::fs::create_dir_all(out_dir)
                    .map_err(|error| format!("创建预览目录失败：{error}"))?;
                match convert_office_to_pdf(path, out_dir) {
                    Ok(pdf) => match render_pdf_pages(&pdf, out_dir, limit) {
                        Ok(found) => {
                            summary.push_str(&format!(
                                "\n已通过 LibreOffice 转 PDF 并渲染前 {} 页（110 DPI，作为图片附件返回，请核对版式与分页）。",
                                found.len()
                            ));
                            images.extend(found);
                        }
                        Err(error) => summary.push_str(&format!(
                            "\n已转为 PDF 但未生成页图：{error}。可在 设置 → 运行环境 点击「一键安装 Office 库」后重试。"
                        )),
                    },
                    Err(error) => summary.push_str(&format!(
                        "\n未生成页图：{error}；当前仅返回结构摘要，无法核对视觉版式。"
                    )),
                }
            } else {
                summary.push_str("\n（当前模型未开启视觉能力，未渲染页图；仅返回结构摘要。）");
            }
        }
        "image" => {
            let detail = image::image_dimensions(path)
                .map(|(width, height)| format!("，{width}×{height} 像素"))
                .unwrap_or_default();
            summary.push_str(&format!(
                "图片产物：{name}（{}，{} 格式{detail}）",
                describe_size(size),
                kind_for(name)
            ));
            if render_pages {
                images.push(path.to_path_buf());
                summary.push_str("\n原图已作为图片附件返回，请直接查看画面内容。");
            } else {
                summary.push_str(
                    "\n（当前模型未开启视觉能力，无法查看图片内容；可在模型设置中开启视觉。）",
                );
            }
        }
        "markdown" | "text" | "html" | "csv" => {
            let content = build(path, name)?;
            let text = content.text.unwrap_or_default();
            let chars = text.chars().count();
            let lines = text.lines().count();
            let snippet: String = text.chars().take(1200).collect();
            summary.push_str(&format!(
                "{} 产物：{name}（{}，{lines} 行，{chars} 字符）\n{}",
                kind.to_ascii_uppercase(),
                describe_size(size),
                snippet
            ));
            if content.truncated || chars > 1200 {
                summary.push_str("\n…（内容已截断）");
            }
        }
        _ => {
            summary.push_str(&format!(
                "暂不支持预览该类型：{name}（{}）",
                describe_size(size)
            ));
        }
    }
    Ok(RenderedPreview { summary, images })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "openwork-preview-{tag}-{}",
            crate::models::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn previews_markdown_and_csv_as_text() {
        let dir = temp_dir("md");
        let md = dir.join("notes.md");
        std::fs::write(&md, "# 标题\n\n正文").unwrap();
        let content = build(&md, "notes.md").unwrap();
        assert_eq!(content.kind, "markdown");
        assert_eq!(content.text.as_deref(), Some("# 标题\n\n正文"));
        assert!(!content.truncated);

        let csv = dir.join("sales.csv");
        std::fs::write(&csv, "a,b\n1,2\n").unwrap();
        let content = build(&csv, "sales.csv").unwrap();
        assert_eq!(content.kind, "csv");
        assert!(content.text.unwrap().contains("1,2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn previews_image_as_data_url() {
        let dir = temp_dir("img");
        let png = dir.join("pic.png");
        std::fs::write(&png, [0x89u8, 0x50, 0x4e, 0x47]).unwrap();
        let content = build(&png, "pic.png").unwrap();
        assert_eq!(content.kind, "image");
        assert!(content.data_url.unwrap().starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_summarizes_text_and_handles_unsupported_without_side_effects() {
        let dir = temp_dir("render");
        let md = dir.join("notes.md");
        std::fs::write(&md, "# 标题\n\n正文内容").unwrap();
        let out = dir.join("out");
        let rendered = render(&md, "notes.md", 2, false, &out).unwrap();
        assert!(rendered.summary.contains("MARKDOWN"));
        assert!(rendered.summary.contains("正文内容"));
        assert!(rendered.images.is_empty());

        let bin = dir.join("archive.bin");
        std::fs::write(&bin, [0u8, 1, 2]).unwrap();
        let unsupported = render(&bin, "archive.bin", 2, false, &out).unwrap();
        assert!(unsupported.summary.contains("暂不支持预览"));
        assert!(unsupported.images.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncates_long_text_and_marks_unsupported() {
        let dir = temp_dir("misc");
        let long = dir.join("long.txt");
        let text = "a".repeat(MAX_TEXT_CHARS + 10);
        std::fs::write(&long, text).unwrap();
        let content = build(&long, "long.txt").unwrap();
        assert!(content.truncated);
        assert_eq!(content.text.unwrap().chars().count(), MAX_TEXT_CHARS);

        let bin = dir.join("archive.bin");
        std::fs::write(&bin, [0u8, 1, 2]).unwrap();
        let content = build(&bin, "archive.bin").unwrap();
        assert_eq!(content.kind, "unsupported");
        assert!(content.text.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
