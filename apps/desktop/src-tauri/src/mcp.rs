use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use base64::Engine;
use glob::{MatchOptions, Pattern};
use ignore::{DirEntry, WalkBuilder};
use regex::RegexBuilder;

use rmcp::{
    ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolRequestParams, CallToolResult, ContentBlock, GetSkillRequestParams, GetSkillResult,
        ListSkillsResult, PaginatedRequestParams, ReadResourceDirectoryRequestParams,
        ReadResourceDirectoryResult, ReadResourceRequestParams, ReadResourceResponse,
        ServerCapabilities, ServerConfig,
    },
    schemars,
    service::{Peer, RequestContext},
    tool, tool_handler, tool_router,
};
use serde_json::{Map, Value};
use similar::{ChangeTag, TextDiff};

use crate::error::{AppError, AppResult};
use crate::models::{ToolInfo, WorkspaceRoot, truncate_chars};
use crate::skills::{self, SkillCatalogs};
use crate::snapshots::atomic_write;

pub(crate) type WorkspaceDirs = Arc<RwLock<Vec<WorkspaceRoot>>>;

pub(crate) const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;
const MAX_OUTPUT_CHARS: usize = 40_000;
const MAX_LIST_ENTRIES: usize = 200;
const MAX_GLOB_RESULTS: usize = 500;
const MAX_GREP_MATCHES: usize = 300;
const MAX_GREP_LINE_CHARS: usize = 400;
const MAX_GREP_CONTEXT: u32 = 5;
const MAX_READ_PAGE_CHARS: usize = 10_000;
const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: u64 = 20 * 1024 * 1024;
const SEARCH_SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".next",
    ".turbo",
    "build",
    "coverage",
    "__pycache__",
    ".venv",
    "venv",
];

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct GrepRequest {
    #[schemars(description = "要搜索的正则表达式（逐行匹配）")]
    pub pattern: String,
    #[serde(default)]
    #[schemars(description = "搜索范围：相对工作区的目录或文件路径，默认整个工作区（.）")]
    pub path: Option<String>,
    #[serde(default)]
    #[schemars(description = "可选的文件名过滤通配符，例如 *.ts 或 **/*.rs")]
    pub glob: Option<String>,
    #[serde(default)]
    #[schemars(description = "按文件类型过滤，例如 ts、tsx、py、rs、go、md；也可继续使用 glob")]
    pub file_type: Option<String>,
    #[serde(default)]
    #[schemars(description = "是否区分大小写，默认 false")]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    #[schemars(description = "输出模式：content（默认，返回 文件:行号:内容）、files_with_matches（只返回命中的文件）或 count（每个文件的命中数）")]
    pub output_mode: Option<String>,
    #[serde(default)]
    #[schemars(description = "匹配行前后各展示几行上下文，默认 0，上限 5（仅 content 模式）")]
    pub context: Option<u32>,
    #[serde(default)]
    #[schemars(description = "跳过前面的 N 条结果用于分页，默认 0")]
    pub offset: Option<u32>,
    #[serde(default)]
    #[schemars(description = "最多返回的匹配数（content 模式为匹配行数，其他模式为文件数），默认 100，上限 300")]
    pub max_results: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct GlobRequest {
    #[schemars(description = "文件通配符，例如 **/*.ts、*.json；不含 / 时按文件名在任意目录匹配")]
    pub pattern: String,
    #[serde(default)]
    #[schemars(description = "搜索范围：相对工作区的目录路径，默认整个工作区（.）")]
    pub path: Option<String>,
    #[serde(default)]
    #[schemars(description = "最多返回的文件数，默认 200，上限 500")]
    pub max_results: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileListRequest {
    #[serde(default)]
    #[schemars(description = "相对工作区的目录路径，默认当前目录（.）")]
    pub path: Option<String>,
    #[serde(default)]
    #[schemars(description = "递归深度，1-3，默认 2")]
    pub depth: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileReadRequest {
    #[schemars(description = "相对工作区的文件路径，例如 reports/weekly.md")]
    pub path: String,
    #[serde(default)]
    #[schemars(description = "起始行号（从 1 开始，可选；文本文件）")]
    pub start_line: Option<u32>,
    #[serde(default)]
    #[schemars(description = "结束行号（含，可选；文本文件）")]
    pub end_line: Option<u32>,
    #[serde(default)]
    #[schemars(description = "PDF 起始页（从 1 开始，可选）")]
    pub page_start: Option<u32>,
    #[serde(default)]
    #[schemars(description = "PDF 结束页（含，可选）")]
    pub page_end: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct EditOperation {
    #[schemars(description = "要替换的原文片段，必须与文件内容精确匹配（含缩进与换行），且默认必须唯一；空字符串表示在文件开头插入")]
    pub old: String,
    #[schemars(description = "替换后的新内容")]
    pub new: String,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct EditRequest {
    #[schemars(description = "相对工作区的已有文本文件路径")]
    pub path: String,
    #[schemars(description = "按顺序应用的编辑列表；任一条失败则整体不写入")]
    pub edits: Vec<EditOperation>,
    #[serde(default)]
    #[schemars(description = "为 true 时替换 old 的全部匹配，默认 false（要求唯一匹配）")]
    pub replace_all: Option<bool>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileMoveRequest {
    #[schemars(description = "源路径（相对工作区，文件或目录）")]
    pub from: String,
    #[schemars(description = "目标路径（相对工作区）")]
    pub to: String,
    #[serde(default)]
    #[schemars(description = "目标已存在时是否覆盖，默认 false")]
    pub overwrite: Option<bool>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileCopyRequest {
    #[schemars(description = "源路径（相对工作区，文件或目录）")]
    pub from: String,
    #[schemars(description = "目标路径（相对工作区）")]
    pub to: String,
    #[serde(default)]
    #[schemars(description = "目标已存在时是否覆盖，默认 false")]
    pub overwrite: Option<bool>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileDeleteRequest {
    #[schemars(description = "要删除的文件或目录路径（相对工作区，不能是工作区根目录）")]
    pub path: String,
    #[serde(default)]
    #[schemars(description = "递归删除非空目录时必须设为 true，默认 false")]
    pub recursive: Option<bool>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileMkdirRequest {
    #[schemars(description = "要创建的目录路径（相对工作区）")]
    pub path: String,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct FileWriteRequest {
    #[schemars(description = "相对工作区的文件路径，例如 reports/weekly.md")]
    pub path: String,
    #[schemars(description = "要写入的完整文本内容")]
    pub content: String,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct TerminalRunRequest {
    #[schemars(description = "要在工作区执行的 shell 命令")]
    pub command: String,
    #[serde(default)]
    #[schemars(description = "一句话说明这条命令的目的，会展示给用户审批")]
    pub reason: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProcessStartRequest {
    #[schemars(description = "要在后台启动的长驻命令（如开发服务器、watch、REPL）")]
    pub command: String,
    #[serde(default)]
    #[schemars(description = "工作目录（工作区内的相对路径，可选，默认工作区首目录）")]
    pub cwd: Option<String>,
    #[serde(default)]
    #[schemars(description = "可选 shell 路径，默认使用系统 shell")]
    pub shell: Option<String>,
    #[serde(default)]
    #[schemars(description = "简短标签，便于在进程列表中识别")]
    pub label: Option<String>,
    #[serde(default)]
    #[schemars(description = "为 true 时任务结束/取消后不自动终止该进程（默认 false）")]
    pub keep_alive: Option<bool>,
    #[serde(default)]
    #[schemars(description = "一句话说明启动目的，会展示给用户审批")]
    pub reason: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProcessOutputRequest {
    #[schemars(description = "process_start 返回的进程 id")]
    pub process_id: String,
    #[serde(default)]
    #[schemars(description = "等待新输出的毫秒数（0-30000，默认 0 立即返回）")]
    pub wait_ms: Option<u64>,
    #[serde(default)]
    #[schemars(description = "上次返回的 next_cursor，用于只读取新增输出；省略则从头读取")]
    pub cursor: Option<u64>,
    #[serde(default)]
    #[schemars(description = "本次最多返回的字符数，默认 8000")]
    pub max_chars: Option<usize>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProcessInputRequest {
    #[schemars(description = "进程 id")]
    pub process_id: String,
    #[schemars(description = "写入标准输入的内容（需要换行时末尾加 
）")]
    pub data: String,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProcessSignalRequest {
    #[schemars(description = "进程 id")]
    pub process_id: String,
    #[schemars(description = "信号：interrupt（Ctrl-C 风格中断）或 terminate（结束进程树）")]
    pub signal: String,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProcessStopRequest {
    #[schemars(description = "进程 id")]
    pub process_id: String,
    #[serde(default)]
    #[schemars(description = "强制结束进程树，默认 true")]
    pub force: Option<bool>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ProcessListRequest {}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct WebSearchRequest {
    #[schemars(description = "要搜索的关键词或问题")]
    pub query: String,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct WebFetchRequest {
    #[schemars(description = "要读取的 http:// 或 https:// 网址")]
    pub url: String,
    #[serde(default)]
    #[schemars(description = "返回格式：markdown（默认）、text 或 html")]
    pub format: Option<String>,
    #[serde(default)]
    #[schemars(description = "可选超时秒数（1-120，默认 30）")]
    pub timeout: Option<u64>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ScreenCaptureRequest {
    #[serde(default)]
    #[schemars(description = "显示器编号（从 1 开始，1 为主显示器；省略则为主显示器）")]
    pub monitor: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct WindowListRequest {}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct WindowFocusRequest {
    #[serde(default)]
    #[schemars(description = "window_list 返回的窗口 id（与 title 二选一）")]
    pub id: Option<u32>,
    #[serde(default)]
    #[schemars(description = "窗口标题或标题子串（与 id 二选一）")]
    pub title: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct MouseMoveRequest {
    #[schemars(description = "截图坐标 x（像素）")]
    pub x: i32,
    #[schemars(description = "截图坐标 y（像素）")]
    pub y: i32,
    #[serde(default)]
    #[schemars(description = "显示器编号，省略为主显示器；使用对应截屏的 monitor 编号")]
    pub monitor: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct MouseClickRequest {
    #[serde(default)]
    #[schemars(description = "截图坐标 x（与 y 同时省略则在鼠标当前位置点击）")]
    pub x: Option<i32>,
    #[serde(default)]
    #[schemars(description = "截图坐标 y")]
    pub y: Option<i32>,
    #[serde(default)]
    #[schemars(description = "鼠标按键：left（默认）、right、middle")]
    pub button: Option<String>,
    #[serde(default)]
    #[schemars(description = "点击次数：1 单击（默认）、2 双击")]
    pub count: Option<u32>,
    #[serde(default)]
    #[schemars(description = "显示器编号，省略为主显示器")]
    pub monitor: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct MouseDragRequest {
    #[schemars(description = "起点截图坐标 x")]
    pub from_x: i32,
    #[schemars(description = "起点截图坐标 y")]
    pub from_y: i32,
    #[schemars(description = "终点截图坐标 x")]
    pub to_x: i32,
    #[schemars(description = "终点截图坐标 y")]
    pub to_y: i32,
    #[serde(default)]
    #[schemars(description = "鼠标按键：left（默认）、right、middle")]
    pub button: Option<String>,
    #[serde(default)]
    #[schemars(description = "拖拽时长毫秒数，默认 350")]
    pub duration_ms: Option<u32>,
    #[serde(default)]
    #[schemars(description = "显示器编号，省略为主显示器")]
    pub monitor: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct MouseScrollRequest {
    #[schemars(description = "滚动格数：正数向下/向右滚动，负数向上/向左滚动")]
    pub amount: i32,
    #[serde(default)]
    #[schemars(description = "滚动方向：vertical（默认，纵向）或 horizontal（横向）")]
    pub axis: Option<String>,
    #[serde(default)]
    #[schemars(description = "可选：先移动到该截图坐标再滚动")]
    pub x: Option<i32>,
    #[serde(default)]
    #[schemars(description = "可选：先移动到该截图坐标再滚动")]
    pub y: Option<i32>,
    #[serde(default)]
    #[schemars(description = "显示器编号，省略为主显示器")]
    pub monitor: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct KeyPressRequest {
    #[schemars(description = "按键或组合键，例如 enter、esc、ctrl+c、ctrl+shift+s、alt+tab、f5")]
    pub keys: String,
    #[serde(default)]
    #[schemars(description = "连按次数，默认 1")]
    pub count: Option<u32>,
}

#[allow(dead_code)]
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct TypeTextRequest {
    #[schemars(description = "要输入的文本（支持中文与换行，换行会按回车）")]
    pub text: String,
}

#[derive(Clone)]
pub struct BuiltinMcp {
    workspace: WorkspaceDirs,
    skill_catalogs: SkillCatalogs,
    tool_router: ToolRouter<Self>,
}

fn tool_err(message: impl Into<String>) -> ErrorData {
    ErrorData::internal_error(message.into(), None)
}

struct SearchTarget {
    target: PathBuf,
    prefix: String,
}

fn is_skipped_dir(name: &str) -> bool {
    SEARCH_SKIP_DIRS
        .iter()
        .any(|dir| name.eq_ignore_ascii_case(dir))
}

fn walk_files(target: &SearchTarget) -> impl Iterator<Item = DirEntry> {
    let mut builder = WalkBuilder::new(&target.target);
    builder
        .hidden(true)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(false);
    builder.filter_entry(|entry| {
        if entry.depth() == 0 {
            return true;
        }
        let name = entry.file_name().to_string_lossy();
        if entry.file_type().is_some_and(|kind| kind.is_dir()) {
            !is_skipped_dir(&name)
        } else {
            name != ".DS_Store"
        }
    });
    builder.build().filter_map(Result::ok)
}

/// Returns `(path relative to search target, display path from workspace root)`.
fn entry_paths(target: &SearchTarget, entry: &DirEntry) -> (String, String) {
    let rel = entry
        .path()
        .strip_prefix(&target.target)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let display = if rel.is_empty() {
        if target.prefix.is_empty() {
            ".".to_string()
        } else {
            target.prefix.clone()
        }
    } else if target.prefix.is_empty() {
        rel.clone()
    } else {
        format!("{}/{}", target.prefix, rel)
    };
    (rel, display)
}

fn expand_braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_string()];
    };
    let rest = &pattern[open + 1..];
    let mut depth = 0usize;
    let mut close = None;
    for (offset, ch) in rest.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' if depth == 0 => {
                close = Some(open + 1 + offset);
                break;
            }
            '}' => depth -= 1,
            _ => {}
        }
    }
    let Some(close) = close else {
        return vec![pattern.to_string()];
    };
    let inner = &pattern[open + 1..close];
    let prefix = &pattern[..open];
    let suffix = &pattern[close + 1..];
    let mut options = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, ch) in inner.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                options.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    options.push(&inner[start..]);
    if options.len() < 2 {
        return vec![pattern.to_string()];
    }
    let mut out = Vec::new();
    for option in options {
        out.extend(expand_braces(&format!("{prefix}{option}{suffix}")));
        if out.len() > 64 {
            break;
        }
    }
    out
}

fn compile_globs(pattern: &str) -> Result<Vec<Pattern>, String> {
    let normalized = pattern.trim().replace('\\', "/");
    let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
    let mut patterns = Vec::new();
    for expanded in expand_braces(normalized) {
        let compiled = Pattern::new(&expanded)
            .map_err(|error| format!("通配符无效（{expanded}）：{error}"))?;
        patterns.push(compiled);
    }
    Ok(patterns)
}

fn glob_matches(patterns: &[Pattern], rel_path: &str, file_name: &str) -> bool {
    let options = MatchOptions {
        case_sensitive: !cfg!(windows),
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    patterns.iter().any(|pattern| {
        if pattern.as_str().contains('/') {
            pattern.matches_path_with(Path::new(rel_path), options)
        } else {
            pattern.matches_path_with(Path::new(file_name), options)
        }
    })
}

fn truncate_line(line: &str) -> String {
    if line.chars().count() <= MAX_GREP_LINE_CHARS {
        return line.to_string();
    }
    let mut out: String = line.chars().take(MAX_GREP_LINE_CHARS).collect();
    out.push('…');
    out
}

/// Reads a text file as UTF-8, falling back to GBK for legacy Chinese encodings.
/// Binary files (containing NUL bytes) are skipped.
pub(crate) fn read_text_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    if let Ok(text) = std::str::from_utf8(&bytes) {
        return Some(text.to_string());
    }
    let (decoded, _, had_errors) = encoding_rs::GBK.decode(&bytes);
    if had_errors {
        None
    } else {
        Some(decoded.into_owned())
    }
}

fn type_extensions(kind: &str) -> Result<Vec<String>, String> {
    let normalized = kind.trim().trim_start_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return Err("type 不能为空".to_string());
    }
    let extensions: &[&str] = match normalized.as_str() {
        "ts" | "typescript" => &["ts"],
        "tsx" => &["tsx"],
        "js" | "javascript" => &["js", "jsx", "mjs", "cjs"],
        "jsx" => &["jsx"],
        "py" | "python" => &["py", "pyi"],
        "rs" | "rust" => &["rs"],
        "go" => &["go"],
        "java" => &["java"],
        "kt" | "kotlin" => &["kt", "kts"],
        "c" => &["c", "h"],
        "cpp" | "c++" => &["cpp", "cc", "cxx", "hpp", "hh", "hxx", "h"],
        "cs" | "csharp" => &["cs"],
        "rb" | "ruby" => &["rb"],
        "php" => &["php"],
        "sh" | "bash" | "shell" => &["sh", "bash", "zsh"],
        "md" | "markdown" => &["md", "mdx", "markdown"],
        "json" => &["json"],
        "yaml" | "yml" => &["yaml", "yml"],
        "toml" => &["toml"],
        "html" => &["html", "htm"],
        "css" => &["css", "scss", "sass", "less"],
        "vue" => &["vue"],
        "sql" => &["sql"],
        "xml" => &["xml"],
        "swift" => &["swift"],
        "dart" => &["dart"],
        "lua" => &["lua"],
        "scala" => &["scala"],
        _ => return Ok(vec![format!(".{normalized}")]),
    };
    Ok(extensions.iter().map(|ext| format!(".{ext}")).collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GrepMode {
    Content,
    Files,
    Count,
}

impl GrepMode {
    fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            None | Some("") | Some("content") => Ok(Self::Content),
            Some("files_with_matches") | Some("files") => Ok(Self::Files),
            Some("count") => Ok(Self::Count),
            Some(other) => Err(format!(
                "output_mode 不支持 {other}，可选 content、files_with_matches、count"
            )),
        }
    }
}

struct GrepOptions {
    mode: GrepMode,
    context: usize,
    offset: usize,
    limit: usize,
    include_glob: Option<Vec<Pattern>>,
    file_types: Option<Vec<String>>,
}

fn filters_allow(options: &GrepOptions, rel: &str, file_name: &str) -> bool {
    if let Some(patterns) = &options.include_glob
        && !glob_matches(patterns, rel, file_name)
    {
        return false;
    }
    if let Some(extensions) = &options.file_types {
        let lower = file_name.to_ascii_lowercase();
        return extensions.iter().any(|ext| lower.ends_with(ext.as_str()));
    }
    true
}

fn finalize_grep(text: String) -> String {
    if text.chars().count() > MAX_OUTPUT_CHARS {
        let clipped: String = text.chars().take(MAX_OUTPUT_CHARS).collect();
        return format!("{clipped}\n…（输出已截断）");
    }
    text
}

fn grep_search(
    targets: &[SearchTarget],
    regex: &regex::Regex,
    options: &GrepOptions,
    raw_pattern: &str,
) -> String {
    match options.mode {
        GrepMode::Files => {
            let mut files: Vec<String> = Vec::new();
            let mut skipped = 0usize;
            let mut truncated = false;
            'outer: for target in targets {
                for entry in walk_files(target) {
                    if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                        continue;
                    }
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    if meta.len() > MAX_READ_BYTES {
                        continue;
                    }
                    let (rel, display) = entry_paths(target, &entry);
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if !filters_allow(options, &rel, &file_name) {
                        continue;
                    }
                    let Some(content) = read_text_file(entry.path()) else {
                        continue;
                    };
                    if !content.lines().any(|line| regex.is_match(line)) {
                        continue;
                    }
                    if skipped < options.offset {
                        skipped += 1;
                        continue;
                    }
                    files.push(display);
                    if files.len() >= options.limit {
                        truncated = true;
                        break 'outer;
                    }
                }
            }
            if files.is_empty() {
                return format!("没有找到匹配 {raw_pattern} 的内容");
            }
            let mut text = if truncated {
                format!(
                    "匹配 {raw_pattern} 的文件（显示前 {} 个，可缩小范围或调大 max_results）：\n",
                    files.len()
                )
            } else {
                format!("匹配 {raw_pattern} 共 {} 个文件：\n", files.len())
            };
            text.push_str(&files.join("\n"));
            finalize_grep(text)
        }
        GrepMode::Count => {
            let mut rows: Vec<String> = Vec::new();
            let mut skipped = 0usize;
            let mut truncated = false;
            'outer: for target in targets {
                for entry in walk_files(target) {
                    if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                        continue;
                    }
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    if meta.len() > MAX_READ_BYTES {
                        continue;
                    }
                    let (rel, display) = entry_paths(target, &entry);
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if !filters_allow(options, &rel, &file_name) {
                        continue;
                    }
                    let Some(content) = read_text_file(entry.path()) else {
                        continue;
                    };
                    let count = content.lines().filter(|line| regex.is_match(line)).count();
                    if count == 0 {
                        continue;
                    }
                    if skipped < options.offset {
                        skipped += 1;
                        continue;
                    }
                    rows.push(format!("{display}: {count}"));
                    if rows.len() >= options.limit {
                        truncated = true;
                        break 'outer;
                    }
                }
            }
            if rows.is_empty() {
                return format!("没有找到匹配 {raw_pattern} 的内容");
            }
            let mut text = if truncated {
                format!(
                    "匹配 {raw_pattern}（显示前 {} 个文件，可缩小范围或调大 max_results）：\n",
                    rows.len()
                )
            } else {
                format!("匹配 {raw_pattern} 共 {} 个文件有命中：\n", rows.len())
            };
            text.push_str(&rows.join("\n"));
            finalize_grep(text)
        }
        GrepMode::Content => {
            let context = options.context;
            let mut output: Vec<String> = Vec::new();
            let mut matched_shown = 0usize;
            let mut skipped = 0usize;
            let mut truncated = false;
            'outer: for target in targets {
                for entry in walk_files(target) {
                    if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                        continue;
                    }
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    if meta.len() > MAX_READ_BYTES {
                        continue;
                    }
                    let (rel, display) = entry_paths(target, &entry);
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if !filters_allow(options, &rel, &file_name) {
                        continue;
                    }
                    let Some(content) = read_text_file(entry.path()) else {
                        continue;
                    };
                    let lines: Vec<&str> = content.lines().collect();
                    if lines.is_empty() {
                        continue;
                    }
                    let mut ranges: Vec<(usize, usize)> = Vec::new();
                    for (index, line) in lines.iter().enumerate() {
                        if !regex.is_match(line) {
                            continue;
                        }
                        if skipped < options.offset {
                            skipped += 1;
                            continue;
                        }
                        let start = index.saturating_sub(context);
                        let end = (index + context).min(lines.len() - 1);
                        let merged = match ranges.last_mut() {
                            Some(last) if start <= last.1 + 1 => {
                                last.1 = last.1.max(end);
                                true
                            }
                            _ => false,
                        };
                        if !merged {
                            ranges.push((start, end));
                        }
                        matched_shown += 1;
                        if matched_shown >= options.limit {
                            truncated = true;
                            break;
                        }
                    }
                    if !ranges.is_empty() {
                        if !output.is_empty() {
                            output.push("--".to_string());
                        }
                        for (range_index, (start, end)) in ranges.iter().enumerate() {
                            if range_index > 0 {
                                output.push("--".to_string());
                            }
                            for line_index in *start..=*end {
                                output.push(format!(
                                    "{display}:{}:{}",
                                    line_index + 1,
                                    truncate_line(lines[line_index].trim_end())
                                ));
                            }
                        }
                    }
                    if truncated {
                        break 'outer;
                    }
                }
            }
            if output.is_empty() {
                return format!("没有找到匹配 {raw_pattern} 的内容");
            }
            let mut text = if truncated {
                format!(
                    "匹配 {raw_pattern}（显示前 {matched_shown} 条，可缩小范围或调大 max_results）：\n"
                )
            } else {
                format!("匹配 {raw_pattern} 共 {matched_shown} 处：\n")
            };
            text.push_str(&output.join("\n"));
            finalize_grep(text)
        }
    }
}

fn glob_search(
    targets: &[SearchTarget],
    patterns: &[Pattern],
    limit: usize,
    raw_pattern: &str,
) -> String {
    let mut matches: Vec<String> = Vec::new();
    let mut truncated = false;
    'outer: for target in targets {
        for entry in walk_files(target) {
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let (rel, display) = entry_paths(target, &entry);
            let file_name = entry.file_name().to_string_lossy().to_string();
            if glob_matches(patterns, &rel, &file_name) {
                matches.push(display);
                if matches.len() >= limit {
                    truncated = true;
                    break 'outer;
                }
            }
        }
    }
    if matches.is_empty() {
        return format!("没有匹配 {raw_pattern} 的文件");
    }
    matches.sort();
    let mut text = if truncated {
        format!(
            "匹配 {raw_pattern}（显示前 {} 个文件，可缩小范围或调大 max_results）：\n",
            matches.len()
        )
    } else {
        format!("匹配 {raw_pattern} 共 {} 个文件：\n", matches.len())
    };
    text.push_str(&matches.join("\n"));
    if text.chars().count() > MAX_OUTPUT_CHARS {
        let clipped: String = text.chars().take(MAX_OUTPUT_CHARS).collect();
        return format!("{clipped}\n…（输出已截断）");
    }
    text
}


pub(crate) fn load_roots(workspace: &WorkspaceDirs) -> Result<Vec<WorkspaceRoot>, String> {
    let guard = workspace
        .read()
        .map_err(|_| "工作区状态不可用".to_string())?;
    if guard.is_empty() {
        return Err("尚未创建或选择工作区".to_string());
    }
    let mut roots = Vec::new();
    for root in guard.iter() {
        let canonical = root.path.canonicalize().map_err(|error| {
            format!(
                "工作区文件夹不可用：{}（{error}）",
                root.path.display()
            )
        })?;
        if !canonical.is_dir() {
            return Err(format!("工作区路径不是目录：{}", root.path.display()));
        }
        roots.push(WorkspaceRoot {
            label: root.label.clone(),
            path: canonical,
        });
    }
    Ok(roots)
}

fn split_label(input: &str) -> Option<(&str, &str)> {
    let normalized = input.trim().trim_start_matches("./");
    if normalized.is_empty() {
        return None;
    }
    let mut parts = normalized.splitn(2, '/');
    let label = parts.next()?;
    let rest = parts.next().unwrap_or("");
    Some((label, rest))
}

/// Resolves a virtual workspace path into `(root_path, target_path, display_path)`.
/// Single-folder workspaces keep plain relative paths; multi-folder workspaces
/// prefix paths with the folder label (e.g. `docs/notes/a.md`).
pub(crate) fn resolve_existing_in(
    roots: &[WorkspaceRoot],
    relative: &str,
) -> Result<(PathBuf, PathBuf, String), String> {
    let input = relative.trim();
    if input.is_empty() {
        return Err("路径不能为空".to_string());
    }
    if roots.len() == 1 {
        let root = &roots[0];
        let candidate = Path::new(input);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.path.join(candidate)
        };
        let canonical = joined
            .canonicalize()
            .map_err(|e| format!("无法访问 {input}：{e}"))?;
        if !canonical.starts_with(&root.path) {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        let inner = canonical
            .strip_prefix(&root.path)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let display = if inner.is_empty() {
            ".".to_string()
        } else {
            inner
        };
        return Ok((root.path.clone(), canonical, display));
    }
    if Path::new(input).is_absolute() {
        return Err(format!("路径超出工作区范围：{input}"));
    }
    let (label, rest) = split_label(input)
        .ok_or_else(|| format!("路径超出工作区范围：{input}"))?;
    let root = roots
        .iter()
        .find(|root| root.label == label)
        .ok_or_else(|| format!("路径超出工作区范围：{input}"))?;
    if rest.is_empty() || rest == "." {
        return Ok((root.path.clone(), root.path.clone(), root.label.clone()));
    }
    let joined = root.path.join(rest);
    let canonical = joined
        .canonicalize()
        .map_err(|e| format!("无法访问 {input}：{e}"))?;
    if !canonical.starts_with(&root.path) {
        return Err(format!("路径超出工作区范围：{input}"));
    }
    let inner = canonical
        .strip_prefix(&root.path)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let display = if inner.is_empty() {
        root.label.clone()
    } else {
        format!("{}/{}", root.label, inner)
    };
    Ok((root.path.clone(), canonical, display))
}

pub(crate) fn resolve_existing(
    workspace: &WorkspaceDirs,
    relative: &str,
) -> Result<(PathBuf, String), String> {
    let roots = load_roots(workspace)?;
    let (_, target, display) = resolve_existing_in(&roots, relative)?;
    Ok((target, display))
}

pub(crate) fn resolve_for_write_in(
    roots: &[WorkspaceRoot],
    relative: &str,
) -> Result<(PathBuf, String), String> {
    let input = relative.trim();
    if input.is_empty() {
        return Err("路径不能为空".to_string());
    }
    if Path::new(input)
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("路径不能包含 ..".to_string());
    }
    let (root_path, label, rest): (PathBuf, Option<String>, String) = if roots.len() == 1 {
        (roots[0].path.clone(), None, input.to_string())
    } else {
        if Path::new(input).is_absolute() {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        let (label, rest) = split_label(input)
            .ok_or_else(|| format!("路径超出工作区范围：{input}"))?;
        let root = roots
            .iter()
            .find(|root| root.label == label)
            .ok_or_else(|| format!("路径超出工作区范围：{input}"))?;
        if rest.is_empty() || rest == "." {
            return Err("请提供完整的文件路径".to_string());
        }
        (root.path.clone(), Some(root.label.clone()), rest.to_string())
    };
    let candidate = Path::new(&rest);
    if label.is_some() && candidate.is_absolute() {
        return Err(format!("路径超出工作区范围：{input}"));
    }
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root_path.join(candidate)
    };
    let file_name = joined
        .file_name()
        .ok_or_else(|| "请提供完整的文件路径".to_string())?
        .to_os_string();
    let parent = joined
        .parent()
        .ok_or_else(|| "请提供完整的文件路径".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("无法创建目录：{e}"))?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|e| format!("无法访问目录：{e}"))?;
    if !canonical_parent.starts_with(&root_path) {
        return Err(format!("路径超出工作区范围：{input}"));
    }
    let target = canonical_parent.join(file_name);
    if target.exists() {
        let canonical_target = target
            .canonicalize()
            .map_err(|e| format!("无法访问目标文件：{e}"))?;
        if !canonical_target.starts_with(&root_path) {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        if canonical_target.is_dir() {
            return Err(format!("目标是目录，无法写入：{input}"));
        }
    }
    let inner = target
        .strip_prefix(&root_path)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| input.to_string());
    let relative = match label {
        Some(label) => format!("{label}/{inner}"),
        None => inner,
    };
    Ok((target, relative))
}

pub(crate) fn resolve_for_write(
    workspace: &WorkspaceDirs,
    relative: &str,
) -> Result<(PathBuf, String), String> {
    let roots = load_roots(workspace)?;
    resolve_for_write_in(&roots, relative)
}

fn reject_parent_dir(input: &str) -> Result<(), String> {
    if Path::new(input)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("路径不能包含 ..".to_string());
    }
    Ok(())
}

/// Resolves a destination path inside the workspace without creating any directories.
pub(crate) fn resolve_destination_in(
    roots: &[WorkspaceRoot],
    relative: &str,
) -> Result<(PathBuf, String), String> {
    let input = relative.trim();
    if input.is_empty() {
        return Err("路径不能为空".to_string());
    }
    reject_parent_dir(input)?;
    let (root_path, label, rest): (PathBuf, Option<String>, String) = if roots.len() == 1 {
        (roots[0].path.clone(), None, input.to_string())
    } else {
        if Path::new(input).is_absolute() {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        let (label, rest) = split_label(input)
            .ok_or_else(|| format!("路径超出工作区范围：{input}"))?;
        let root = roots
            .iter()
            .find(|root| root.label == label)
            .ok_or_else(|| format!("路径超出工作区范围：{input}"))?;
        if rest.is_empty() || rest == "." {
            return Err("不能操作工作区根目录".to_string());
        }
        (root.path.clone(), Some(root.label.clone()), rest.to_string())
    };
    let candidate = Path::new(&rest);
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for component in candidate.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => return Err("路径不能包含 ..".to_string()),
            _ => return Err(format!("路径超出工作区范围：{input}")),
        }
    }
    if parts.is_empty() {
        return Err("不能操作工作区根目录".to_string());
    }
    let mut current = root_path.clone();
    let mut index = 0usize;
    while index < parts.len() {
        let next = current.join(&parts[index]);
        if !next.exists() {
            break;
        }
        let canonical = next
            .canonicalize()
            .map_err(|error| format!("无法访问目标路径：{error}"))?;
        if !canonical.starts_with(&root_path) {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        current = canonical;
        index += 1;
    }
    for part in &parts[index..] {
        current = current.join(part);
    }
    if current == root_path {
        return Err("不能操作工作区根目录".to_string());
    }
    let inner = current
        .strip_prefix(&root_path)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| rest.clone());
    let display = match label {
        Some(label) => format!("{label}/{inner}"),
        None => inner,
    };
    Ok((current, display))
}

fn normalize_newlines(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

fn diff_line_counts(old: &str, new: &str) -> (u32, u32) {
    if old == new {
        return (0, 0);
    }
    let diff = TextDiff::from_lines(old, new);
    let mut added = 0u32;
    let mut removed = 0u32;
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => added += 1,
            ChangeTag::Delete => removed += 1,
            ChangeTag::Equal => {}
        }
    }
    (added, removed)
}

fn suggest_candidates(text: &str, old: &str) -> Vec<String> {
    let needle = old.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    if needle.is_empty() {
        return Vec::new();
    }
    let probe: String = needle.chars().take(24).collect();
    let mut best: Vec<(usize, String)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let score = if trimmed.contains(&probe) {
            1000 + probe.chars().count()
        } else {
            trimmed
                .chars()
                .zip(needle.chars())
                .take_while(|(left, right)| left == right)
                .count()
        };
        if score >= 4 {
            best.push((
                score,
                format!("第 {} 行：{}", index + 1, truncate_chars(trimmed, 80)),
            ));
        }
    }
    best.sort_by(|a, b| b.0.cmp(&a.0));
    best.truncate(3);
    best.into_iter().map(|(_, line)| line).collect()
}

fn apply_edits(original: &str, edits: &[EditOperation], replace_all: bool) -> Result<String, String> {
    let mut working = normalize_newlines(original);
    for (index, edit) in edits.iter().enumerate() {
        let old = normalize_newlines(&edit.old);
        let new = normalize_newlines(&edit.new);
        if old.is_empty() {
            if !new.is_empty() {
                working.insert_str(0, &new);
            }
            continue;
        }
        let matches: Vec<usize> = working
            .match_indices(&old)
            .map(|(position, _)| position)
            .collect();
        if matches.is_empty() {
            let mut message = format!("第 {} 条编辑未找到匹配片段", index + 1);
            let candidates = suggest_candidates(&working, &old);
            if candidates.is_empty() {
                message.push_str("；未找到相似行，请先用 file_read 确认原文（注意空白与缩进）");
            } else {
                message.push_str("；可能的位置：\n");
                message.push_str(&candidates.join("\n"));
            }
            return Err(message);
        }
        if matches.len() > 1 && !replace_all {
            let mut message = format!(
                "第 {} 条编辑匹配到 {} 处，old 必须唯一匹配（可增加上下文行，或设置 replace_all=true 替换全部）：\n",
                index + 1,
                matches.len()
            );
            let mut details = Vec::new();
            for position in matches.iter().take(8) {
                let line_no = working[..*position].matches('\n').count() + 1;
                let line = working.lines().nth(line_no - 1).unwrap_or("").trim();
                details.push(format!("第 {line_no} 行：{}", truncate_chars(line, 80)));
            }
            message.push_str(&details.join("\n"));
            if matches.len() > 8 {
                message.push_str(&format!("\n…以及另外 {} 处", matches.len() - 8));
            }
            return Err(message);
        }
        if replace_all {
            working = working.replace(&old, &new);
        } else {
            working = working.replacen(&old, &new, 1);
        }
    }
    Ok(working)
}

fn edit_context_snippet(old_lf: &str, new_lf: &str) -> String {
    let diff = TextDiff::from_lines(old_lf, new_lf);
    let new_lines: Vec<&str> = new_lf.lines().collect();
    let mut sections: Vec<String> = Vec::new();
    for group in diff.grouped_ops(2) {
        let Some(first) = group.first() else {
            continue;
        };
        let Some(last) = group.last() else {
            continue;
        };
        let mut start = first.new_range().start.min(new_lines.len());
        let mut end = last.new_range().end.min(new_lines.len());
        if end <= start {
            let anchor = first.old_range().start.min(new_lines.len());
            start = anchor.saturating_sub(2);
            end = (anchor + 2).min(new_lines.len());
        }
        if end <= start {
            continue;
        }
        let mut lines = Vec::new();
        for index in start..end {
            lines.push(format!("{}\t{}", index + 1, new_lines[index]));
        }
        sections.push(lines.join("\n"));
        if sections.len() >= 5 {
            break;
        }
    }
    sections.join("\n…\n")
}

fn copy_dir_recursive(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let destination = to.join(entry.file_name());
        if kind.is_dir() {
            copy_dir_recursive(&entry.path(), &destination)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &destination)?;
        }
    }
    Ok(())
}

fn copy_entry(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        copy_dir_recursive(from, to)
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn move_entry(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_entry(from, to)?;
            if from.is_dir() {
                std::fs::remove_dir_all(from)?;
            } else {
                std::fs::remove_file(from)?;
            }
            Ok(())
        }
    }
}

fn prepare_overwrite(to: &Path, to_display: &str, overwrite: bool) -> Result<(), String> {
    if !to.exists() {
        return Ok(());
    }
    if !overwrite {
        return Err(format!(
            "目标已存在：{to_display}（如需覆盖请设置 overwrite=true）"
        ));
    }
    if to.is_dir() {
        std::fs::remove_dir_all(to).map_err(|error| format!("无法覆盖目标目录：{error}"))
    } else {
        std::fs::remove_file(to).map_err(|error| format!("无法覆盖目标文件：{error}"))
    }
}

fn image_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn read_zip_entry(bytes: &[u8], name: &str) -> Result<String, String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|error| format!("无法打开压缩包：{error}"))?;
    let mut file = archive
        .by_name(name)
        .map_err(|_| format!("压缩包中缺少 {name}"))?;
    let mut content = String::new();
    file.read_to_string(&mut content)
        .map_err(|error| format!("读取压缩包条目失败：{error}"))?;
    Ok(content)
}

fn zip_entry_names(bytes: &[u8]) -> Result<Vec<String>, String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|error| format!("无法打开压缩包：{error}"))?;
    let mut names = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        if let Ok(file) = archive.by_index(index) {
            names.push(file.name().to_string());
        }
    }
    Ok(names)
}

fn decode_xml_reference(name: &str) -> String {
    match name {
        "amp" => "&".to_string(),
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "quot" => "\"".to_string(),
        "apos" => "'".to_string(),
        _ => {
            if let Some(rest) = name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
            {
                u32::from_str_radix(rest, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map(|ch| ch.to_string())
                    .unwrap_or_default()
            } else if let Some(rest) = name.strip_prefix('#') {
                rest.parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|ch| ch.to_string())
                    .unwrap_or_default()
            } else {
                format!("&{name};")
            }
        }
    }
}

fn xml_start_value(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(|value| value.into_owned())
        })
}

fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn docx_heading_level(value: &str) -> Option<usize> {
    let lower = value.to_ascii_lowercase();
    if lower == "title" {
        return Some(1);
    }
    let rest = lower
        .strip_prefix("heading")
        .or_else(|| lower.strip_prefix("标题"))?;
    Some(
        rest.trim_matches(|ch: char| !ch.is_ascii_digit())
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, 6),
    )
}

pub(crate) fn extract_docx_summary(bytes: &[u8]) -> Result<String, String> {
    let xml = read_zip_entry(bytes, "word/document.xml")?;
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut lines: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut paragraph = String::new();
    let mut heading_level = 0usize;
    let mut is_list = false;
    let mut in_table = false;
    let mut in_text = false;
    let mut paragraph_count = 0usize;
    let mut table_count = 0usize;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| format!("解析 DOCX 失败：{error}"))?;
        match event {
            quick_xml::events::Event::Start(element) => {
                match element.local_name().as_ref() {
                    "tbl" => {
                        in_table = true;
                        table_count += 1;
                        table_rows.clear();
                    }
                    "tr" => row.clear(),
                    "tc" => cell.clear(),
                    "p" => {
                        paragraph.clear();
                        heading_level = 0;
                        is_list = false;
                    }
                    "t" => in_text = true,
                    "pStyle" => {
                        if let Some(value) = xml_start_value(&element, "val")
                            && let Some(level) = docx_heading_level(&value)
                        {
                            heading_level = level;
                        }
                    }
                    "numPr" => is_list = true,
                    "br" if in_text => paragraph.push('\n'),
                    _ => {}
                }
            }
            quick_xml::events::Event::Empty(element) => match element.local_name().as_ref() {
                "pStyle" => {
                    if let Some(value) = xml_start_value(&element, "val")
                        && let Some(level) = docx_heading_level(&value)
                    {
                        heading_level = level;
                    }
                }
                "numPr" => is_list = true,
                "br" if in_text => paragraph.push('\n'),
                _ => {}
            },
            quick_xml::events::Event::End(element) => {
                match element.local_name().as_ref() {
                    "t" => in_text = false,
                    "tc" => {
                        row.push(collapse_spaces(&cell));
                        cell.clear();
                    }
                    "tr" => {
                        if !row.is_empty() {
                            table_rows.push(std::mem::take(&mut row));
                        }
                    }
                    "tbl" => {
                        if !table_rows.is_empty() {
                            let columns = table_rows.iter().map(Vec::len).max().unwrap_or(0);
                            for (row_index, cells) in table_rows.iter().enumerate() {
                                let mut padded = cells.clone();
                                padded.resize(columns, String::new());
                                lines.push(format!("| {} |", padded.join(" | ")));
                                if row_index == 0 {
                                    lines.push(format!(
                                        "| {} |",
                                        vec!["---"; columns].join(" | ")
                                    ));
                                }
                            }
                            table_rows.clear();
                        }
                        in_table = false;
                    }
                    "p" => {
                        let text = paragraph.trim().to_string();
                        if in_table {
                            if !text.is_empty() {
                                if !cell.is_empty() {
                                    cell.push(' ');
                                }
                                cell.push_str(&text);
                            }
                        } else if !text.is_empty() {
                            paragraph_count += 1;
                            let prefix = if heading_level > 0 {
                                format!("{} ", "#".repeat(heading_level))
                            } else if is_list {
                                "- ".to_string()
                            } else {
                                String::new()
                            };
                            for (line_index, line) in text.lines().enumerate() {
                                let line = line.trim();
                                if line.is_empty() {
                                    continue;
                                }
                                lines.push(format!(
                                    "{}{}",
                                    if line_index == 0 { prefix.clone() } else { "  ".to_string() },
                                    line
                                ));
                            }
                        }
                        paragraph.clear();
                    }
                    _ => {}
                }
            }
            quick_xml::events::Event::Text(text) => {
                if in_text {
                    paragraph.push_str(&text.xml10_content());
                }
            }
            quick_xml::events::Event::GeneralRef(reference) => {
                if in_text {
                    paragraph.push_str(&decode_xml_reference(&reference.xml10_content()));
                }
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    if lines.is_empty() {
        return Ok("DOCX 中没有可提取的文本".to_string());
    }
    let body = lines.join("\n");
    let truncated = body.chars().count() > MAX_READ_PAGE_CHARS;
    let clipped: String = body.chars().take(MAX_READ_PAGE_CHARS).collect();
    let mut result = format!(
        "DOCX 文档摘要（共 {paragraph_count} 段、{table_count} 个表格）：\n{clipped}"
    );
    if truncated {
        result.push_str("\n…（内容已截断）");
    }
    Ok(result)
}

pub(crate) fn extract_pptx_summary(bytes: &[u8]) -> Result<String, String> {
    let names = zip_entry_names(bytes)?;
    let mut slides: Vec<(u32, String)> = names
        .iter()
        .filter_map(|name| {
            let rest = name.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?;
            let index = rest.parse::<u32>().ok()?;
            Some((index, name.clone()))
        })
        .collect();
    slides.sort_by_key(|(index, _)| *index);
    if slides.is_empty() {
        return Ok("PPTX 中没有找到幻灯片".to_string());
    }
    let mut out: Vec<String> = Vec::new();
    let mut truncated = false;
    for (number, name) in &slides {
        let xml = read_zip_entry(bytes, name)?;
        let mut reader = quick_xml::Reader::from_str(&xml);
        let mut paragraph = String::new();
        let mut texts: Vec<String> = Vec::new();
        let mut in_text = false;
        loop {
            let event = reader
                .read_event()
                .map_err(|error| format!("解析 PPTX 失败：{error}"))?;
            match event {
                quick_xml::events::Event::Start(element) => {
                    match element.local_name().as_ref() {
                        "p" => paragraph.clear(),
                        "t" => in_text = true,
                        _ => {}
                    }
                }
                quick_xml::events::Event::End(element) => match element.local_name().as_ref() {
                    "t" => in_text = false,
                    "p" => {
                        let text = collapse_spaces(&paragraph);
                        if !text.is_empty() {
                            texts.push(text);
                        }
                        paragraph.clear();
                    }
                    _ => {}
                },
                quick_xml::events::Event::Text(text) => {
                    if in_text {
                        paragraph.push_str(&text.xml10_content());
                    }
                }
                quick_xml::events::Event::GeneralRef(reference) => {
                    if in_text {
                        paragraph.push_str(&decode_xml_reference(&reference.xml10_content()));
                    }
                }
                quick_xml::events::Event::Eof => break,
                _ => {}
            }
        }
        if texts.is_empty() {
            continue;
        }
        let block = format!("--- 第 {number} 页 ---\n{}", texts.join("\n"));
        if out.iter().map(|item| item.chars().count()).sum::<usize>() + block.chars().count()
            > MAX_READ_PAGE_CHARS
        {
            truncated = true;
            break;
        }
        out.push(block);
    }
    let mut result = format!("PPTX 演示文稿，共 {} 页：\n{}", slides.len(), out.join("\n\n"));
    if truncated {
        result.push_str("\n…（内容已截断）");
    }
    Ok(result)
}

fn column_label(mut index: usize) -> String {
    let mut label = String::new();
    index += 1;
    while index > 0 {
        let remainder = (index - 1) % 26;
        label.insert(0, (b'A' + remainder as u8) as char);
        index = (index - 1) / 26;
    }
    label
}

fn extract_xlsx_summary(bytes: &[u8]) -> Result<String, String> {
    use calamine::Reader;
    let cursor = std::io::Cursor::new(bytes);
    let mut workbook = calamine::open_workbook_auto_from_rs(cursor)
        .map_err(|error| format!("无法解析 XLSX：{error}"))?;
    let sheets = workbook.sheet_names();
    if sheets.is_empty() {
        return Ok("XLSX 中没有工作表".to_string());
    }
    let mut out: Vec<String> = Vec::new();
    let mut truncated = false;
    for name in sheets {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| format!("读取工作表失败：{error}"))?;
        let (rows, columns) = range.get_size();
        let start = range.start().unwrap_or((0, 0));
        let end = range.end().unwrap_or((0, 0));
        let bounds = if rows > 0 && columns > 0 {
            format!(
                "{}{}:{}",
                column_label(start.1 as usize),
                start.0 + 1,
                {
                    let end_col = column_label(end.1 as usize);
                    format!("{end_col}{}", end.0 + 1)
                }
            )
        } else {
            "空".to_string()
        };
        let mut block = format!("工作表「{name}」：{rows} 行 × {columns} 列（范围 {bounds}）");
        for row in range.rows().take(12) {
            let cells: Vec<String> = row
                .iter()
                .map(|cell| match cell {
                    calamine::Data::Empty => String::new(),
                    other => other.to_string(),
                })
                .collect();
            let line = cells.join("\t").trim_end().to_string();
            if !line.is_empty() {
                block.push_str(&format!("\n  {line}"));
            }
        }
        if rows > 12 {
            block.push_str("\n  …（仅显示前 12 行）");
        }
        if out.iter().map(|item| item.chars().count()).sum::<usize>() + block.chars().count()
            > MAX_READ_PAGE_CHARS
        {
            truncated = true;
            break;
        }
        out.push(block);
    }
    let mut result = format!("XLSX 工作簿摘要：\n{}", out.join("\n\n"));
    if truncated {
        result.push_str("\n…（内容已截断）");
    }
    Ok(result)
}

fn extract_pdf_text(
    bytes: &[u8],
    page_start: Option<u32>,
    page_end: Option<u32>,
) -> Result<String, String> {
    let document = lopdf::Document::load_mem(bytes).map_err(|error| format!("无法解析 PDF：{error}"))?;
    let total = document.get_pages().len() as u32;
    if total == 0 {
        return Ok("PDF 中没有页面".to_string());
    }
    let start = page_start.unwrap_or(1).max(1).min(total);
    let end = page_end.unwrap_or(total).max(start).min(total);
    let mut out = String::new();
    let mut last_page = start;
    let mut next_page: Option<u32> = None;
    let mut any_text = false;
    for page_no in start..=end {
        let chunks = document.extract_text_chunks(&[page_no]);
        let mut page_text = String::new();
        for chunk in chunks {
            match chunk {
                Ok(text) => page_text.push_str(&text),
                Err(error) => page_text.push_str(&format!("[文本提取失败：{error}]")),
            }
        }
        let page_text = page_text.trim();
        if !page_text.is_empty() {
            any_text = true;
        }
        let block = if page_text.is_empty() {
            format!("--- 第 {page_no} 页 ---\n（本页没有可提取的文本，可能为扫描件，需要 OCR 或视觉模型）")
        } else {
            format!("--- 第 {page_no} 页 ---\n{page_text}")
        };
        if !out.is_empty() && out.chars().count() + block.chars().count() > MAX_READ_PAGE_CHARS {
            next_page = Some(page_no);
            break;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&block);
        last_page = page_no;
        if out.chars().count() >= MAX_READ_PAGE_CHARS {
            if page_no < end {
                next_page = Some(page_no + 1);
            }
            break;
        }
    }
    let mut result = format!(
        "PDF 共 {total} 页，显示第 {start}-{last_page} 页：\n{out}"
    );
    if !any_text {
        result.push_str("\n\n提示：所选页面没有可提取文本，可能为扫描件，需要 OCR 或视觉模型处理。");
    }
    if let Some(next) = next_page {
        result.push_str(&format!("\n…（已截断，继续读取请设置 page_start={next}）"));
    } else if last_page < total {
        result.push_str(&format!(
            "\n…（还有 {} 页，继续读取请设置 page_start={}）",
            total - last_page,
            last_page + 1
        ));
    }
    if result.chars().count() > MAX_OUTPUT_CHARS {
        let clipped: String = result.chars().take(MAX_OUTPUT_CHARS).collect();
        return Ok(format!("{clipped}\n…（输出已截断）"));
    }
    Ok(result)
}

impl BuiltinMcp {
    pub fn new(workspace: WorkspaceDirs, skill_catalogs: SkillCatalogs) -> Self {
        Self {
            workspace,
            skill_catalogs,
            tool_router: Self::tool_router(),
        }
    }

    fn roots(&self) -> Result<Vec<WorkspaceRoot>, String> {
        load_roots(&self.workspace)
    }

    fn resolve_existing(&self, relative: &str) -> Result<(PathBuf, String), String> {
        let roots = self.roots()?;
        let (_, target, display) = resolve_existing_in(&roots, relative)?;
        Ok((target, display))
    }

    fn resolve_for_write(&self, relative: &str) -> Result<(PathBuf, String), String> {
        self::resolve_for_write(&self.workspace, relative)
    }

    fn search_targets(&self, path: Option<&str>) -> Result<Vec<SearchTarget>, String> {
        let roots = self.roots()?;
        let input = path.map(str::trim).unwrap_or("");
        if input.is_empty() || input == "." {
            if roots.len() > 1 {
                return Ok(roots
                    .into_iter()
                    .map(|root| SearchTarget {
                        target: root.path,
                        prefix: root.label,
                    })
                    .collect());
            }
            let root = roots
                .into_iter()
                .next()
                .ok_or_else(|| "尚未创建或选择工作区".to_string())?;
            return Ok(vec![SearchTarget {
                target: root.path,
                prefix: String::new(),
            }]);
        }
        let (_, target, display) = resolve_existing_in(&roots, input)?;
        let prefix = if display == "." {
            String::new()
        } else {
            display
        };
        Ok(vec![SearchTarget { target, prefix }])
    }

    fn list_dir_recursive(
        dir: &Path,
        root: &Path,
        depth: u32,
        remaining: &mut usize,
        out: &mut Vec<String>,
    ) {
        if depth == 0 || *remaining == 0 {
            return;
        }
        let mut entries: Vec<_> = match std::fs::read_dir(dir) {
            Ok(read_dir) => read_dir.filter_map(|e| e.ok()).collect(),
            Err(_) => return,
        };
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if *remaining == 0 {
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name == ".git" || name == "node_modules" || name == ".DS_Store" {
                continue;
            }
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| name.clone());
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.is_dir() {
                out.push(format!("{rel}/"));
                *remaining -= 1;
                Self::list_dir_recursive(&path, root, depth - 1, remaining, out);
            } else {
                out.push(format!("{rel} ({} 字节)", meta.len()));
                *remaining -= 1;
            }
        }
    }
}

#[tool_router]
impl BuiltinMcp {
    #[tool(
        description = "列出工作区目录中的文件与子目录。仅可访问用户选择的工作区目录，用于了解已有资料与产出文件。"
    )]
    fn file_list(&self, Parameters(req): Parameters<FileListRequest>) -> Result<String, ErrorData> {
        let roots = self.roots().map_err(tool_err)?;
        let rel = req.path.unwrap_or_else(|| ".".to_string());
        if roots.len() > 1 && (rel.trim().is_empty() || rel.trim() == ".") {
            let mut text = format!(
                "工作区包含 {} 个文件夹（路径需以文件夹标签开头）：\n",
                roots.len()
            );
            for root in &roots {
                text.push_str(&format!("- {}/ -> {}\n", root.label, root.path.display()));
            }
            return Ok(text.trim_end().to_string());
        }
        let (root, dir, display) = resolve_existing_in(&roots, &rel).map_err(tool_err)?;
        if !dir.is_dir() {
            return Err(tool_err(format!("不是目录：{rel}")));
        }
        let depth = req.depth.unwrap_or(2).clamp(1, 3);
        let mut out = Vec::new();
        let mut remaining = MAX_LIST_ENTRIES;
        Self::list_dir_recursive(&dir, &root, depth, &mut remaining, &mut out);
        if out.is_empty() {
            return Ok(format!("目录 {display} 为空"));
        }
        let mut text = format!("目录 {display}（最多 {depth} 层，{MAX_LIST_ENTRIES} 条上限）：\n");
        text.push_str(&out.join("\n"));
        if remaining == 0 {
            text.push_str("\n…（结果已截断）");
        }
        Ok(text)
    }

    #[tool(
        description = "读取工作区中的文件：文本文件返回带行号内容（每行格式为 行号\\t内容），默认单次最多约 1 万字符并提示续读位置，可用 start_line/end_line 分段读取（文件最大 2MB）；PDF 返回页级文本（支持 page_start/page_end，扫描件会提示）；DOCX/XLSX/PPTX 返回结构化摘要；图片（png/jpg/webp）作为图片附件返回（模型未启用视觉能力时会返回文字说明）。"
    )]
    async fn file_read(
        &self,
        Parameters(req): Parameters<FileReadRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        let (path, relative) = self.resolve_existing(&req.path).map_err(tool_err)?;
        let meta =
            std::fs::metadata(&path).map_err(|e| tool_err(format!("无法读取文件信息：{e}")))?;
        if !meta.is_file() {
            return Err(tool_err(format!("不是文件：{}", req.path)));
        }
        let ext = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(mime) = image_mime(&ext) {
            if meta.len() > MAX_IMAGE_BYTES {
                return Err(tool_err(format!(
                    "图片过大（{} 字节），单张上限为 {MAX_IMAGE_BYTES} 字节",
                    meta.len()
                )));
            }
            let path_for_read = path.clone();
            let bytes = tokio::task::spawn_blocking(move || std::fs::read(&path_for_read))
                .await
                .map_err(|error| tool_err(format!("读取图片失败：{error}")))?
                .map_err(|error| tool_err(format!("读取图片失败：{error}")))?;
            if bytes.is_empty() {
                return Err(tool_err(format!("图片文件为空：{relative}")));
            }
            let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
            let text = format!("图片文件 {relative}（{mime}，{} 字节）", bytes.len());
            return Ok(CallToolResult::success(vec![
                ContentBlock::text(text),
                ContentBlock::image(data, mime),
            ]));
        }
        if matches!(ext.as_str(), "pdf" | "docx" | "xlsx" | "pptx") {
            if meta.len() > MAX_DOCUMENT_BYTES {
                return Err(tool_err(format!(
                    "文档过大（{} 字节），单次读取上限为 {MAX_DOCUMENT_BYTES} 字节",
                    meta.len()
                )));
            }
            let path_for_read = path.clone();
            let bytes = tokio::task::spawn_blocking(move || std::fs::read(&path_for_read))
                .await
                .map_err(|error| tool_err(format!("读取文档失败：{error}")))?
                .map_err(|error| tool_err(format!("读取文档失败：{error}")))?;
            let page_start = req.page_start;
            let page_end = req.page_end;
            let kind = ext.clone();
            let result = tokio::task::spawn_blocking(move || match kind.as_str() {
                "pdf" => extract_pdf_text(&bytes, page_start, page_end),
                "docx" => extract_docx_summary(&bytes),
                "pptx" => extract_pptx_summary(&bytes),
                "xlsx" => extract_xlsx_summary(&bytes),
                _ => Err("不支持的文档格式".to_string()),
            })
            .await
            .map_err(|error| tool_err(format!("解析文档失败：{error}")))?
            .map_err(tool_err)?;
            return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "文件 {relative}：\n{result}"
            ))]));
        }
        if meta.len() > MAX_READ_BYTES {
            return Err(tool_err(format!(
                "文件过大（{} 字节），单次读取上限为 {MAX_READ_BYTES} 字节",
                meta.len()
            )));
        }
        let start = req.start_line.map(|value| value.max(1) as usize).unwrap_or(1);
        let requested_end = req.end_line.map(|value| value as usize);
        if let Some(end) = requested_end
            && end < start
        {
            return Err(tool_err("结束行号不能小于起始行号"));
        }
        let content = tokio::task::spawn_blocking(move || read_text_file(&path))
            .await
            .map_err(|error| tool_err(format!("读取文件失败：{error}")))?
            .ok_or_else(|| tool_err(format!("无法读取文本文件（仅支持 UTF-8/GBK）：{relative}")))?;
        let lines: Vec<&str> = content.lines().collect();
        let total = lines.len();
        if total == 0 {
            return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "文件 {relative} 为空"
            ))]));
        }
        if start > total {
            return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "文件 {relative} 共 {total} 行，起始行超出范围"
            ))]));
        }
        let wanted_end = requested_end.unwrap_or(total).min(total);
        let mut out: Vec<String> = Vec::new();
        let mut used = 0usize;
        let mut actual_end = start;
        let mut budget_hit = false;
        for line_no in start..=wanted_end {
            let entry = format!("{line_no}\t{}", lines[line_no - 1]);
            let cost = entry.chars().count() + 1;
            if !out.is_empty() && used + cost > MAX_READ_PAGE_CHARS {
                budget_hit = true;
                break;
            }
            used += cost;
            out.push(entry);
            actual_end = line_no;
        }
        let mut result = out.join("\n");
        if budget_hit || actual_end < total {
            result.push_str(&format!(
                "\n…（已显示第 {start}-{actual_end} 行，共 {total} 行；继续读取请设置 start_line={}）",
                actual_end + 1
            ));
        }
        if result.chars().count() > MAX_OUTPUT_CHARS {
            let clipped: String = result.chars().take(MAX_OUTPUT_CHARS).collect();
            result = format!("{clipped}\n…（输出已截断）");
        }
        Ok(CallToolResult::success(vec![ContentBlock::text(result)]))
    }

    #[tool(
        description = "在工作区内创建或覆盖文本文件（UTF-8）。会自动创建所需子目录；写出的文件会出现在产物的列表中。用于生成报告、表格脚本、Markdown、CSV、HTML 等交付物。"
    )]
    fn file_write(
        &self,
        Parameters(req): Parameters<FileWriteRequest>,
    ) -> Result<String, ErrorData> {
        if req.content.len() > MAX_WRITE_BYTES {
            return Err(tool_err("写入内容超过 2MB 上限"));
        }
        let (path, relative) = self.resolve_for_write(&req.path).map_err(tool_err)?;
        std::fs::write(&path, req.content.as_bytes())
            .map_err(|e| tool_err(format!("写入失败：{e}")))?;
        Ok(format!("已写入 {relative}（{} 字节）", req.content.len()))
    }

    #[tool(
        description = "修改已有文本文件：按精确字符串替换片段（edits 数组，每项含 old/new），适合只改大文件的一小部分。old 必须与原文完全一致（含空白缩进），默认必须唯一匹配（找不到或多处匹配都会报错并给出候选行号，不会模糊替换），可用 replace_all=true 替换全部；old 为空字符串表示在文件开头插入。兼容 CRLF/LF；多条 edits 按顺序应用，任一失败整体不写入。"
    )]
    async fn edit(&self, Parameters(req): Parameters<EditRequest>) -> Result<String, ErrorData> {
        if req.edits.is_empty() {
            return Err(tool_err("edits 不能为空"));
        }
        let (path, relative) = self.resolve_existing(&req.path).map_err(tool_err)?;
        let meta =
            std::fs::metadata(&path).map_err(|e| tool_err(format!("无法读取文件信息：{e}")))?;
        if !meta.is_file() {
            return Err(tool_err(format!("不是文件：{}", req.path)));
        }
        if meta.len() > MAX_READ_BYTES {
            return Err(tool_err(format!(
                "文件过大（{} 字节），单次编辑上限为 {MAX_READ_BYTES} 字节；可用 file_read 分段确认后配合 file_write 重写",
                meta.len()
            )));
        }
        let edits = req.edits;
        let replace_all = req.replace_all.unwrap_or(false);
        let result = tokio::task::spawn_blocking(move || -> Result<String, String> {
            let original = read_text_file(&path)
                .ok_or_else(|| format!("无法读取文本文件（仅支持 UTF-8/GBK）：{relative}"))?;
            let uses_crlf = original.contains("\r\n");
            let original_lf = normalize_newlines(&original);
            let working_lf = apply_edits(&original_lf, &edits, replace_all)?;
            let (added, removed) = diff_line_counts(&original_lf, &working_lf);
            if original_lf == working_lf {
                return Ok(format!("已编辑 {relative}（内容未变化，+0 -0）"));
            }
            let output_text = if uses_crlf {
                working_lf.replace('\n', "\r\n")
            } else {
                working_lf.clone()
            };
            atomic_write(&path, output_text.as_bytes()).map_err(|e| format!("写入失败：{e}"))?;
            let mut text = format!("已编辑 {relative}（+{added} -{removed}）");
            let context = edit_context_snippet(&original_lf, &working_lf);
            if !context.is_empty() {
                text.push_str("\n修改后上下文：\n");
                text.push_str(&context);
            }
            Ok(text)
        })
        .await
        .map_err(|error| tool_err(format!("编辑失败：{error}")))?;
        result.map_err(tool_err)
    }

    #[tool(
        description = "移动或重命名工作区内的文件或目录（from -> to）。目标已存在时默认报错，可设置 overwrite=true 覆盖；不能把目录移动到自身内部，也不能操作工作区根目录。"
    )]
    fn file_move(&self, Parameters(req): Parameters<FileMoveRequest>) -> Result<String, ErrorData> {
        let roots = self.roots().map_err(tool_err)?;
        reject_parent_dir(&req.from).map_err(tool_err)?;
        let (from_root, from_path, from_display) =
            resolve_existing_in(&roots, &req.from).map_err(tool_err)?;
        if from_path == from_root {
            return Err(tool_err("不能移动工作区根目录"));
        }
        let (to_path, to_display) =
            resolve_destination_in(&roots, &req.to).map_err(tool_err)?;
        if from_path == to_path {
            return Err(tool_err("源路径与目标路径相同"));
        }
        if from_path.is_dir() && to_path.starts_with(&from_path) {
            return Err(tool_err("不能把目录移动到自身内部"));
        }
        prepare_overwrite(&to_path, &to_display, req.overwrite.unwrap_or(false))
            .map_err(tool_err)?;
        if let Some(parent) = to_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| tool_err(format!("无法创建目标目录：{error}")))?;
        }
        move_entry(&from_path, &to_path).map_err(|error| tool_err(format!("移动失败：{error}")))?;
        Ok(format!("已将 {from_display} 移动到 {to_display}"))
    }

    #[tool(
        description = "复制工作区内的文件或目录（目录递归复制）。目标已存在时默认报错，可设置 overwrite=true 覆盖；不能复制到自身内部，也不能操作工作区根目录。"
    )]
    fn file_copy(&self, Parameters(req): Parameters<FileCopyRequest>) -> Result<String, ErrorData> {
        let roots = self.roots().map_err(tool_err)?;
        reject_parent_dir(&req.from).map_err(tool_err)?;
        let (from_root, from_path, from_display) =
            resolve_existing_in(&roots, &req.from).map_err(tool_err)?;
        if from_path == from_root {
            return Err(tool_err("不能复制工作区根目录"));
        }
        let (to_path, to_display) =
            resolve_destination_in(&roots, &req.to).map_err(tool_err)?;
        if from_path == to_path {
            return Err(tool_err("源路径与目标路径相同"));
        }
        if from_path.is_dir() && to_path.starts_with(&from_path) {
            return Err(tool_err("不能把目录复制到自身内部"));
        }
        prepare_overwrite(&to_path, &to_display, req.overwrite.unwrap_or(false))
            .map_err(tool_err)?;
        if let Some(parent) = to_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| tool_err(format!("无法创建目标目录：{error}")))?;
        }
        copy_entry(&from_path, &to_path).map_err(|error| tool_err(format!("复制失败：{error}")))?;
        Ok(format!("已复制 {from_display} 到 {to_display}"))
    }

    #[tool(
        description = "删除工作区内的文件或目录。非空目录必须设置 recursive=true 才能递归删除；禁止删除工作区根目录；越出工作区的路径会被拒绝。删除操作需要用户审批。"
    )]
    fn file_delete(
        &self,
        Parameters(req): Parameters<FileDeleteRequest>,
    ) -> Result<String, ErrorData> {
        let roots = self.roots().map_err(tool_err)?;
        reject_parent_dir(&req.path).map_err(tool_err)?;
        let (root_path, target, display) =
            resolve_existing_in(&roots, &req.path).map_err(tool_err)?;
        if target == root_path {
            return Err(tool_err("禁止删除工作区根目录"));
        }
        if target.is_dir() {
            let is_empty = std::fs::read_dir(&target)
                .map(|mut entries| entries.next().is_none())
                .map_err(|error| tool_err(format!("无法读取目录：{error}")))?;
            if is_empty {
                std::fs::remove_dir(&target)
                    .map_err(|error| tool_err(format!("删除目录失败：{error}")))?;
                return Ok(format!("已删除空目录 {display}"));
            }
            if !req.recursive.unwrap_or(false) {
                return Err(tool_err(format!(
                    "目录非空：{display}（如需递归删除请设置 recursive=true）"
                )));
            }
            std::fs::remove_dir_all(&target)
                .map_err(|error| tool_err(format!("递归删除目录失败：{error}")))?;
            return Ok(format!("已递归删除目录 {display}"));
        }
        std::fs::remove_file(&target).map_err(|error| tool_err(format!("删除文件失败：{error}")))?;
        Ok(format!("已删除文件 {display}"))
    }

    #[tool(
        description = "在工作区内创建目录（含所需父目录）；目录已存在时直接返回成功提示。不能操作工作区根目录。"
    )]
    fn file_mkdir(
        &self,
        Parameters(req): Parameters<FileMkdirRequest>,
    ) -> Result<String, ErrorData> {
        let roots = self.roots().map_err(tool_err)?;
        let (target, display) = resolve_destination_in(&roots, &req.path).map_err(tool_err)?;
        if target.exists() {
            if target.is_dir() {
                return Ok(format!("目录已存在：{display}"));
            }
            return Err(tool_err(format!("已存在同名文件：{display}")));
        }
        std::fs::create_dir_all(&target)
            .map_err(|error| tool_err(format!("创建目录失败：{error}")))?;
        Ok(format!("已创建目录 {display}"))
    }

    #[tool(
        description = "在工作区文本文件中按正则表达式逐行搜索内容，默认返回 文件:行号:内容。支持 glob/type 过滤、output_mode（content、files_with_matches、count）、context 上下文行、offset 分页；默认不区分大小写、遵循 .gitignore 并自动跳过 .git、node_modules、target、dist 等目录。查找内容优先用它，不要用 terminal_run 调 grep/findstr。"
    )]
    async fn grep(&self, Parameters(req): Parameters<GrepRequest>) -> Result<String, ErrorData> {
        let raw_pattern = req.pattern.trim().to_string();
        if raw_pattern.is_empty() {
            return Err(tool_err("pattern 不能为空"));
        }
        let case_sensitive = req.case_sensitive.unwrap_or(false);
        let regex = RegexBuilder::new(&raw_pattern)
            .case_insensitive(!case_sensitive)
            .build()
            .map_err(|error| tool_err(format!("正则表达式无效：{error}")))?;
        let include_glob = match req
            .glob
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(pattern) => Some(compile_globs(pattern).map_err(tool_err)?),
            None => None,
        };
        let file_types = match req
            .file_type
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(kind) => Some(type_extensions(kind).map_err(tool_err)?),
            None => None,
        };
        let mode = GrepMode::parse(req.output_mode.as_deref()).map_err(tool_err)?;
        let options = GrepOptions {
            mode,
            context: req.context.unwrap_or(0).min(MAX_GREP_CONTEXT) as usize,
            offset: req.offset.unwrap_or(0) as usize,
            limit: req
                .max_results
                .map(|value| value as usize)
                .unwrap_or(100)
                .clamp(1, MAX_GREP_MATCHES),
            include_glob,
            file_types,
        };
        let targets = self.search_targets(req.path.as_deref()).map_err(tool_err)?;
        tokio::task::spawn_blocking(move || {
            grep_search(&targets, &regex, &options, &raw_pattern)
        })
        .await
        .map_err(|error| tool_err(format!("搜索失败：{error}")))
    }

    #[tool(
        description = "按通配符查找工作区内的文件路径，支持 *、?、** 和 {a,b}，例如 **/*.ts、apps/*/package.json；不含 / 时按文件名在任意目录匹配。默认遵循 .gitignore 并自动跳过 .git、node_modules、target、dist 等目录。"
    )]
    async fn glob(&self, Parameters(req): Parameters<GlobRequest>) -> Result<String, ErrorData> {
        let raw_pattern = req.pattern.trim().to_string();
        if raw_pattern.is_empty() {
            return Err(tool_err("pattern 不能为空"));
        }
        let patterns = compile_globs(&raw_pattern).map_err(tool_err)?;
        let limit = req
            .max_results
            .map(|value| value as usize)
            .unwrap_or(200)
            .clamp(1, MAX_GLOB_RESULTS);
        let targets = self.search_targets(req.path.as_deref()).map_err(tool_err)?;
        tokio::task::spawn_blocking(move || {
            glob_search(&targets, &patterns, limit, &raw_pattern)
        })
        .await
        .map_err(|error| tool_err(format!("查找失败：{error}")))
    }

    #[tool(
        description = "在工作区执行终端 shell 命令。每次执行都必须先获得用户明确批准；适用于运行脚本生成 Office 文档、处理数据、批量重命名等文件工具做不到的操作。命令在工作区目录下运行，超时会被终止。"
    )]
    fn terminal_run(
        &self,
        Parameters(req): Parameters<TerminalRunRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("终端命令只能由宿主在用户审批后执行"))
    }

    #[tool(
        description = "在后台启动长驻进程（开发服务器、watch、REPL、交互式脚本等），返回 process_id 与初始输出；2 秒内若已退出会直接返回退出码和输出。需要审批。任务结束时默认自动终止，除非 keep_alive=true。"
    )]
    fn process_start(
        &self,
        Parameters(req): Parameters<ProcessStartRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("后台进程只能由宿主执行"))
    }

    #[tool(
        description = "读取后台进程的增量输出（按 cursor 续读），可等待 wait_ms 毫秒直到有新输出或进程退出；返回输出文本、next_cursor、是否仍在运行与退出码。"
    )]
    fn process_output(
        &self,
        Parameters(req): Parameters<ProcessOutputRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("后台进程只能由宿主执行"))
    }

    #[tool(description = "向后台进程的标准输入写入数据，用于交互式命令或 REPL。")]
    fn process_input(
        &self,
        Parameters(req): Parameters<ProcessInputRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("后台进程只能由宿主执行"))
    }

    #[tool(
        description = "向后台进程发送信号：interrupt（Ctrl-C 风格中断当前命令）或 terminate（结束进程树）。"
    )]
    fn process_signal(
        &self,
        Parameters(req): Parameters<ProcessSignalRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("后台进程只能由宿主执行"))
    }

    #[tool(description = "结束后台进程（默认强制结束整个进程树）。")]
    fn process_stop(
        &self,
        Parameters(req): Parameters<ProcessStopRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("后台进程只能由宿主执行"))
    }

    #[tool(description = "列出当前任务/会话启动的后台进程（id、命令、状态、启动时间）。")]
    fn process_list(
        &self,
        Parameters(req): Parameters<ProcessListRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("后台进程只能由宿主执行"))
    }

    #[tool(
        description = "联网搜索互联网上的最新信息与外部资料，返回标题、链接、发布时间和摘要。适用于知识截止日期之后、实时事件或需要外部来源的问题；回答时请保留来源链接。"
    )]
    fn web_search(
        &self,
        Parameters(req): Parameters<WebSearchRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("网页搜索只能由宿主执行"))
    }

    #[tool(
        description = "读取 http:// 或 https:// 网页的正文内容并返回，默认转换为 Markdown（也可选 text 或 html）。用于在搜索后查看来源原文、核对细节或读取用户给出的链接。"
    )]
    fn web_fetch(
        &self,
        Parameters(req): Parameters<WebFetchRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("网页读取只能由宿主执行"))
    }

    #[tool(
        description = "截取屏幕截图并返回图像、图像尺寸与当前焦点窗口、鼠标位置。用于查看桌面当前界面；后续鼠标操作使用此截图的像素坐标（并传入返回的 monitor 编号，主屏可省略）。"
    )]
    fn screen_capture(
        &self,
        Parameters(req): Parameters<ScreenCaptureRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "列出当前桌面上的窗口（id、应用名、标题、位置尺寸、是否最小化/聚焦）。用 id 配合 window_focus 切换要操作的应用。"
    )]
    fn window_list(&self, Parameters(req): Parameters<WindowListRequest>) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "按窗口 id 或标题（子串匹配）激活并置前窗口，便于随后截屏并操作该应用。"
    )]
    fn window_focus(
        &self,
        Parameters(req): Parameters<WindowFocusRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "将鼠标移动到截图坐标 (x, y)（使用最近一次 screen_capture 的坐标与该截图的 monitor 编号，工具会自动换算到屏幕真实位置）。"
    )]
    fn mouse_move(
        &self,
        Parameters(req): Parameters<MouseMoveRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "在截图坐标 (x, y) 处点击鼠标（x、y 同时省略则在当前位置点击）；button 可选 left（默认）、right、middle，count=2 为双击。"
    )]
    fn mouse_click(
        &self,
        Parameters(req): Parameters<MouseClickRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "按住鼠标从截图坐标 (from_x, from_y) 拖拽到 (to_x, to_y)，用于选中文本、拖动窗口或滑块。"
    )]
    fn mouse_drag(
        &self,
        Parameters(req): Parameters<MouseDragRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "滚动鼠标滚轮：amount 为正数向下滚动、负数向上滚动，axis=horizontal 时横向滚动；可选 x、y 先移动鼠标到截图坐标。"
    )]
    fn mouse_scroll(
        &self,
        Parameters(req): Parameters<MouseScrollRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "按下按键或组合键，例如 enter、esc、tab、ctrl+c、ctrl+shift+s、alt+tab、f5；count 可连按多次。"
    )]
    fn key_press(
        &self,
        Parameters(req): Parameters<KeyPressRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }

    #[tool(
        description = "向当前焦点窗口输入一段文本（支持中文与多行，换行会按回车）。输入前先确认目标输入框已获得焦点。"
    )]
    fn type_text(
        &self,
        Parameters(req): Parameters<TypeTextRequest>,
    ) -> Result<String, ErrorData> {
        let _ = req;
        Err(tool_err("电脑控制只能由宿主执行"))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for BuiltinMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_skills_with_directory_read()
                .build(),
        )
        .with_instructions(
            "OpenWork 内置本地工具：文件读写编辑与文件管理、需审批的终端执行、联网搜索与网页正文读取，仅限当前工作区；开启电脑控制后可截屏、枚举/切换窗口并模拟鼠标键盘操作本机桌面。",
        )
    }

    async fn list_skills(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListSkillsResult, ErrorData> {
        skills::builtin_list_skills(&self.skill_catalogs, request, context).await
    }

    async fn get_skill(
        &self,
        request: GetSkillRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetSkillResult, ErrorData> {
        skills::builtin_get_skill(&self.skill_catalogs, request, context).await
    }

    async fn read_resource_directory(
        &self,
        request: ReadResourceDirectoryRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceDirectoryResult, ErrorData> {
        skills::builtin_read_resource_directory(&self.skill_catalogs, request, context).await
    }

    async fn list_resources(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::ListResourcesResult, ErrorData> {
        skills::builtin_list_resources(&self.skill_catalogs, request, context).await
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        skills::builtin_read_resource(&self.skill_catalogs, request, context).await
    }
}

/// Starts the built-in MCP server and client over an in-process duplex pipe.
/// Everything stays inside the single Rust process — no stdio, no extra binary.
pub async fn start_builtin_mcp(
    workspace: WorkspaceDirs,
    skill_catalogs: SkillCatalogs,
) -> AppResult<Peer<RoleClient>> {
    let server = BuiltinMcp::new(workspace, skill_catalogs);
    let (server_transport, client_transport) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        match server.serve(server_transport).await {
            Ok(running) => {
                let _ = running.waiting().await;
            }
            Err(error) => eprintln!("[openwork] built-in MCP server stopped: {error}"),
        }
    });
    let client = ()
        .serve(client_transport)
        .await
        .map_err(|error| AppError::msg(format!("内置 MCP 服务初始化失败：{error}")))?;
    let peer = client.peer().clone();
    tokio::spawn(async move {
        let _ = client.waiting().await;
    });
    Ok(peer)
}

pub async fn list_tools(peer: &Peer<RoleClient>) -> AppResult<Vec<ToolInfo>> {
    let tools = peer
        .list_all_tools()
        .await
        .map_err(|error| AppError::msg(format!("读取工具列表失败：{error}")))?;
    Ok(tools
        .into_iter()
        .map(|tool| ToolInfo {
            name: tool.name.to_string(),
            description: tool.description.map(|d| d.to_string()).unwrap_or_default(),
        })
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolImage {
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Clone)]
pub struct ToolCallOutput {
    pub text: String,
    pub images: Vec<ToolImage>,
    pub is_error: bool,
}

/// Calls a tool through the in-process MCP client, preserving image content blocks.
pub async fn call_tool_detailed(
    peer: &Peer<RoleClient>,
    name: &str,
    arguments: &Value,
) -> AppResult<ToolCallOutput> {
    let arguments: Map<String, Value> = match arguments {
        Value::Object(map) => map.clone(),
        Value::Null => Map::new(),
        _ => return Err(AppError::msg("工具参数必须是 JSON 对象")),
    };
    let result = peer
        .call_tool(CallToolRequestParams::new(name.to_string()).with_arguments(arguments))
        .await
        .map_err(|error| AppError::msg(format!("调用工具 {name} 失败：{error}")))?;

    let mut text = String::new();
    let mut images = Vec::new();
    for block in &result.content {
        match block {
            ContentBlock::Text(content) => {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&content.text);
            }
            ContentBlock::Image(image) => {
                images.push(ToolImage {
                    mime: image.mime_type.clone(),
                    data: image.data.clone(),
                });
            }
            _ => {}
        }
    }
    if text.is_empty()
        && let Some(structured) = &result.structured_content
    {
        text = serde_json::to_string_pretty(structured)?;
    }
    Ok(ToolCallOutput {
        text,
        images,
        is_error: result.is_error.unwrap_or(false),
    })
}

/// Calls a tool through the in-process MCP client. Returns `(text, is_error)`.
pub async fn call_tool(
    peer: &Peer<RoleClient>,
    name: &str,
    arguments: &Value,
) -> AppResult<(String, bool)> {
    let output = call_tool_detailed(peer, name, arguments).await?;
    Ok((output.text, output.is_error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_workspace() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openwork-mcp-test-{}", crate::models::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn builtin_mcp_roundtrip() {
        let ws = temp_workspace();
        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        let peer = start_builtin_mcp(workspace, std::sync::Arc::new(Vec::new()))
            .await
            .unwrap();

        let tools = list_tools(&peer).await.unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"file_list"));
        assert!(names.contains(&"file_read"));
        assert!(names.contains(&"file_write"));
        assert!(names.contains(&"grep"));
        assert!(names.contains(&"glob"));
        assert!(names.contains(&"terminal_run"));
        assert!(names.contains(&"web_search"));
        assert!(names.contains(&"web_fetch"));

        let (text, is_error) = call_tool(
            &peer,
            "file_write",
            &json!({"path": "notes/hello.md", "content": "第一行\n第二行\n"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("已写入"));
        assert!(ws.join("notes/hello.md").exists());

        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "notes/hello.md"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("第二行"));

        let (text, is_error) = call_tool(&peer, "file_list", &json!({"path": "."}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("notes/hello.md"));

        let error = call_tool(
            &peer,
            "file_write",
            &json!({"path": "../escape.txt", "content": "nope"}),
        )
        .await
        .expect_err("path traversal must be rejected");
        assert!(error.to_string().contains(".."));
        assert!(!ws.parent().unwrap().join("escape.txt").exists());

        let error = call_tool(&peer, "terminal_run", &json!({"command": "echo hi"}))
            .await
            .expect_err("terminal_run must never run without host approval");
        assert!(error.to_string().contains("审批"));

        let error = call_tool(&peer, "web_search", &json!({"query": "rust"}))
            .await
            .expect_err("web_search must be executed by the host");
        assert!(error.to_string().contains("宿主"));

        let error = call_tool(&peer, "web_fetch", &json!({"url": "https://example.com"}))
            .await
            .expect_err("web_fetch must be executed by the host");
        assert!(error.to_string().contains("宿主"));

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn grep_and_glob_search_workspace() {
        let ws = temp_workspace();
        std::fs::create_dir_all(ws.join("src/orders")).unwrap();
        std::fs::create_dir_all(ws.join("node_modules/pkg")).unwrap();
        std::fs::create_dir_all(ws.join("target/debug")).unwrap();
        std::fs::write(
            ws.join("src/main.ts"),
            "import { OrdersModule } from './orders/module'\nconst name = 'Main'\n",
        )
        .unwrap();
        std::fs::write(ws.join("src/orders/module.ts"), "export class OrdersModule {}\n").unwrap();
        std::fs::write(ws.join("src/orders/module.test.ts"), "describe('orders', () => {})\n")
            .unwrap();
        std::fs::write(ws.join("README.md"), "# Demo\norders module overview\n").unwrap();
        std::fs::write(ws.join("node_modules/pkg/index.js"), "orders module\n").unwrap();
        std::fs::write(ws.join("target/debug/out.js"), "orders module\n").unwrap();

        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        let peer = start_builtin_mcp(workspace, std::sync::Arc::new(Vec::new()))
            .await
            .unwrap();

        let (text, is_error) = call_tool(&peer, "grep", &json!({"pattern": "ordersmodule"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/main.ts:1:"), "{text}");
        assert!(text.contains("src/orders/module.ts:1:"), "{text}");
        assert!(!text.contains("node_modules"), "{text}");
        assert!(!text.contains("target/"), "{text}");

        let (text, is_error) = call_tool(
            &peer,
            "grep",
            &json!({"pattern": "OrdersModule", "glob": "*.ts", "case_sensitive": true}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/main.ts:1:"), "{text}");
        assert!(text.contains("src/orders/module.ts:1:"), "{text}");
        assert!(!text.contains("README.md"), "{text}");

        let (text, is_error) = call_tool(&peer, "grep", &json!({"pattern": "nope-not-found"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("没有找到"), "{text}");

        let error = call_tool(&peer, "grep", &json!({"pattern": "("}))
            .await
            .expect_err("invalid regex must surface an error");
        assert!(error.to_string().contains("正则"), "{error}");

        let (text, is_error) = call_tool(&peer, "glob", &json!({"pattern": "**/*.ts"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/main.ts"), "{text}");
        assert!(text.contains("src/orders/module.ts"), "{text}");
        assert!(text.contains("src/orders/module.test.ts"), "{text}");
        assert!(!text.contains("node_modules"), "{text}");

        let (text, is_error) = call_tool(&peer, "glob", &json!({"pattern": "*.{md,json}"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("README.md"), "{text}");

        let (text, is_error) =
            call_tool(&peer, "glob", &json!({"pattern": "*.ts", "path": "src/orders"}))
                .await
                .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/orders/module.ts"), "{text}");
        assert!(!text.contains("src/main.ts"), "{text}");

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn grep_modes_ignore_rules_and_file_read_paging() {
        let ws = temp_workspace();
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::create_dir_all(ws.join("generated")).unwrap();
        std::fs::write(ws.join(".gitignore"), "generated/\nignored.ts\n").unwrap();
        std::fs::write(
            ws.join("src/app.ts"),
            "line one\nconst target = 1;\nline three\nline four\nline five\n",
        )
        .unwrap();
        std::fs::write(ws.join("ignored.ts"), "const target = 2;\n").unwrap();
        std::fs::write(ws.join("generated/out.ts"), "const target = 3;\n").unwrap();
        std::fs::write(ws.join(".hidden.ts"), "const target = 4;\n").unwrap();
        std::fs::write(ws.join("src/app.md"), "const target = docs\n").unwrap();
        let big: String = (1..=400)
            .map(|index| format!("row {index} some padding text here\n"))
            .collect();
        std::fs::write(ws.join("big.txt"), big).unwrap();

        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        let peer = start_builtin_mcp(workspace, std::sync::Arc::new(Vec::new()))
            .await
            .unwrap();

        let (text, is_error) = call_tool(&peer, "grep", &json!({"pattern": "target"})).await.unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/app.ts:2:const target = 1;"), "{text}");
        assert!(text.contains("src/app.md:1:const target = docs"), "{text}");
        assert!(!text.contains("ignored.ts"), "{text}");
        assert!(!text.contains("generated/"), "{text}");
        assert!(!text.contains(".hidden.ts"), "{text}");

        let (text, is_error) = call_tool(
            &peer,
            "grep",
            &json!({"pattern": "target", "output_mode": "files_with_matches", "file_type": "ts"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("共 1 个文件"), "{text}");
        assert!(text.contains("src/app.ts"), "{text}");
        assert!(!text.contains("src/app.md"), "{text}");

        let (text, is_error) = call_tool(
            &peer,
            "grep",
            &json!({"pattern": "line", "output_mode": "count"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/app.ts: 4"), "{text}");

        let (text, is_error) = call_tool(&peer, "grep", &json!({"pattern": "target", "context": 1}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/app.ts:1:line one"), "{text}");
        assert!(text.contains("src/app.ts:2:const target = 1;"), "{text}");
        assert!(text.contains("src/app.ts:3:line three"), "{text}");

        let (text, is_error) = call_tool(
            &peer,
            "grep",
            &json!({"pattern": "line", "offset": 1, "max_results": 1}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("src/app.ts:3:line three"), "{text}");
        assert!(!text.contains("src/app.ts:1:"), "{text}");

        let (text, is_error) = call_tool(
            &peer,
            "file_read",
            &json!({"path": "src/app.ts"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(
            text,
            "1\tline one\n2\tconst target = 1;\n3\tline three\n4\tline four\n5\tline five"
        );

        let (text, is_error) = call_tool(
            &peer,
            "file_read",
            &json!({"path": "src/app.ts", "start_line": 2, "end_line": 3}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.starts_with("2\tconst target = 1;\n3\tline three"), "{text}");
        assert!(
            text.contains("已显示第 2-3 行，共 5 行；继续读取请设置 start_line=4"),
            "{text}"
        );

        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "big.txt"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.starts_with("1\trow 1 some padding text here"), "{text}");
        assert!(text.contains("继续读取请设置 start_line="), "{text}");
        assert!(!text.contains("400\trow 400"), "{text}");

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn builtin_mcp_serves_skills_extension() {
        let ws = temp_workspace();
        let skills_root = temp_workspace();
        let skill_dir = skills_root.join("weekly-report");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: weekly-report\ndescription: 生成周报\n---\n\n# 步骤\n收集要点\n",
        )
        .unwrap();
        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.clone(),
        }]));
        let catalogs = crate::skills::load_catalogs(&skills_root, &[]);
        let peer = start_builtin_mcp(workspace, catalogs).await.unwrap();

        let skills = peer.list_all_skills().await.unwrap();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].name(), "weekly-report");
        assert!(skills[0].uri.starts_with("skill://global/"));

        let got = peer
            .get_skill(GetSkillRequestParams::new(skills[0].uri.clone()))
            .await
            .unwrap();
        assert_eq!(got.skill.name(), "weekly-report");

        let contents = peer
            .read_resource(ReadResourceRequestParams::new(skills[0].uri.clone()))
            .await
            .unwrap();
        let text = contents
            .contents
            .iter()
            .filter_map(|block| match block {
                rmcp::model::ResourceContents::TextResourceContents { text, .. } => {
                    Some(text.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("收集要点"));

        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&skills_root);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn multi_root_workspace_resolves_by_folder_label() {
        let docs = temp_workspace();
        let assets = temp_workspace();
        std::fs::write(docs.join("readme.md"), "docs readme").unwrap();
        std::fs::write(assets.join("logo.txt"), "asset").unwrap();
        let workspace = Arc::new(RwLock::new(vec![
            WorkspaceRoot {
                label: "docs".to_string(),
                path: docs.clone(),
            },
            WorkspaceRoot {
                label: "assets".to_string(),
                path: assets.clone(),
            },
        ]));
        let peer = start_builtin_mcp(workspace, std::sync::Arc::new(Vec::new()))
            .await
            .unwrap();

        let (text, is_error) = call_tool(&peer, "file_list", &json!({"path": "."}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("docs/"));
        assert!(text.contains("assets/"));

        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "docs/readme.md"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(text, "1\tdocs readme");

        let (text, is_error) = call_tool(
            &peer,
            "file_write",
            &json!({"path": "assets/out/notes.txt", "content": "written"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("assets/out/notes.txt"));
        assert_eq!(
            std::fs::read_to_string(assets.join("out/notes.txt")).unwrap(),
            "written"
        );

        let error = call_tool(&peer, "file_read", &json!({"path": "other/readme.md"}))
            .await
            .expect_err("unknown folder label must be rejected");
        assert!(error.to_string().contains("超出工作区"));
        let error = call_tool(
            &peer,
            "file_write",
            &json!({"path": "docs/../escape.txt", "content": "nope"}),
        )
        .await
        .expect_err("path traversal must be rejected");
        assert!(error.to_string().contains(".."));
        let error = call_tool(&peer, "file_read", &json!({"path": "docs/missing.md"}))
            .await
            .expect_err("missing files must error");
        assert!(error.to_string().contains("无法访问"));

        let _ = std::fs::remove_dir_all(&docs);
        let _ = std::fs::remove_dir_all(&assets);
    }

    async fn workspace_peer(ws: &Path) -> Peer<RoleClient> {
        let workspace = Arc::new(RwLock::new(vec![WorkspaceRoot {
            label: "workspace".to_string(),
            path: ws.to_path_buf(),
        }]));
        start_builtin_mcp(workspace, std::sync::Arc::new(Vec::new()))
            .await
            .unwrap()
    }

    fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options = zip::write::SimpleFileOptions::default();
            for (name, content) in entries {
                writer.start_file(*name, options).unwrap();
                writer.write_all(content.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn sample_pdf(text: &str) -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let content = Stream::new(
            dictionary! {},
            format!("BT /F1 24 Tf 72 720 Td ({text}) Tj ET").into_bytes(),
        );
        let content_id = document.add_object(content);
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        let mut out = Vec::new();
        document.save_to(&mut out).unwrap();
        out
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn edit_tool_handles_matching_crlf_and_replace_all() {
        let ws = temp_workspace();
        let peer = workspace_peer(&ws).await;
        std::fs::write(ws.join("app.txt"), "alpha\nbeta\ngamma\nbeta\n").unwrap();

        let (text, is_error) = call_tool(
            &peer,
            "edit",
            &json!({"path": "app.txt", "edits": [{"old": "alpha", "new": "ALPHA"}]}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("+1 -1"), "{text}");
        assert!(text.contains("ALPHA"), "{text}");
        assert_eq!(
            std::fs::read_to_string(ws.join("app.txt")).unwrap(),
            "ALPHA\nbeta\ngamma\nbeta\n"
        );

        let error = call_tool(
            &peer,
            "edit",
            &json!({"path": "app.txt", "edits": [{"old": "beta", "new": "B"}]}),
        )
        .await
        .expect_err("ambiguous edit must fail");
        assert!(error.to_string().contains("2 处"), "{error}");
        assert!(error.to_string().contains("第 2 行"), "{error}");
        assert_eq!(
            std::fs::read_to_string(ws.join("app.txt")).unwrap(),
            "ALPHA\nbeta\ngamma\nbeta\n"
        );

        let (text, is_error) = call_tool(
            &peer,
            "edit",
            &json!({"path": "app.txt", "edits": [{"old": "beta", "new": "B"}], "replace_all": true}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(
            std::fs::read_to_string(ws.join("app.txt")).unwrap(),
            "ALPHA\nB\ngamma\nB\n"
        );

        let error = call_tool(
            &peer,
            "edit",
            &json!({
                "path": "app.txt",
                "edits": [{"old": "ALPHA", "new": "A"}, {"old": "missing", "new": "x"}]
            }),
        )
        .await
        .expect_err("failed edit must not write");
        assert!(error.to_string().contains("第 2 条"), "{error}");
        assert_eq!(
            std::fs::read_to_string(ws.join("app.txt")).unwrap(),
            "ALPHA\nB\ngamma\nB\n"
        );

        std::fs::write(ws.join("win.txt"), "line1\r\nline2\r\nline3\r\n").unwrap();
        let (text, is_error) = call_tool(
            &peer,
            "edit",
            &json!({
                "path": "win.txt",
                "edits": [{"old": "line2\nline3", "new": "line2\nline3-changed"}]
            }),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(
            std::fs::read_to_string(ws.join("win.txt")).unwrap(),
            "line1\r\nline2\r\nline3-changed\r\n"
        );

        std::fs::write(ws.join("empty.txt"), "").unwrap();
        let (text, is_error) = call_tool(
            &peer,
            "edit",
            &json!({"path": "empty.txt", "edits": [{"old": "", "new": "first line\n"}]}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(
            std::fs::read_to_string(ws.join("empty.txt")).unwrap(),
            "first line\n"
        );

        let error = call_tool(
            &peer,
            "edit",
            &json!({"path": "missing.txt", "edits": [{"old": "a", "new": "b"}]}),
        )
        .await
        .expect_err("missing file must error");
        assert!(error.to_string().contains("无法访问"), "{error}");

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn file_management_tools_guard_and_operate() {
        let ws = temp_workspace();
        let peer = workspace_peer(&ws).await;
        std::fs::create_dir_all(ws.join("src/nested")).unwrap();
        std::fs::write(ws.join("src/nested/a.txt"), "a").unwrap();
        std::fs::write(ws.join("root.txt"), "root").unwrap();

        let (text, is_error) = call_tool(
            &peer,
            "file_move",
            &json!({"from": "root.txt", "to": "docs/root-moved.txt"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(!ws.join("root.txt").exists());
        assert_eq!(
            std::fs::read_to_string(ws.join("docs/root-moved.txt")).unwrap(),
            "root"
        );

        std::fs::write(ws.join("other.txt"), "other").unwrap();
        let error = call_tool(
            &peer,
            "file_move",
            &json!({"from": "other.txt", "to": "docs/root-moved.txt"}),
        )
        .await
        .expect_err("existing target must require overwrite");
        assert!(error.to_string().contains("目标已存在"), "{error}");
        let (text, is_error) = call_tool(
            &peer,
            "file_move",
            &json!({"from": "other.txt", "to": "docs/root-moved.txt", "overwrite": true}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(
            std::fs::read_to_string(ws.join("docs/root-moved.txt")).unwrap(),
            "other"
        );

        let (text, is_error) = call_tool(
            &peer,
            "file_copy",
            &json!({"from": "src", "to": "copy"}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert_eq!(
            std::fs::read_to_string(ws.join("copy/nested/a.txt")).unwrap(),
            "a"
        );

        let error = call_tool(
            &peer,
            "file_copy",
            &json!({"from": "src", "to": "src/inner"}),
        )
        .await
        .expect_err("copying dir into itself must fail");
        assert!(error.to_string().contains("自身内部"), "{error}");

        let (text, is_error) = call_tool(&peer, "file_mkdir", &json!({"path": "new/dir"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(ws.join("new/dir").is_dir());

        let error = call_tool(&peer, "file_delete", &json!({"path": "src"}))
            .await
            .expect_err("non-empty dir needs recursive");
        assert!(error.to_string().contains("recursive"), "{error}");
        assert!(ws.join("src/nested/a.txt").exists());
        let (text, is_error) = call_tool(
            &peer,
            "file_delete",
            &json!({"path": "src", "recursive": true}),
        )
        .await
        .unwrap();
        assert!(!is_error, "{text}");
        assert!(!ws.join("src").exists());

        let error = call_tool(&peer, "file_delete", &json!({"path": "."}))
            .await
            .expect_err("deleting root must fail");
        assert!(error.to_string().contains("根目录"), "{error}");
        let error = call_tool(&peer, "file_move", &json!({"from": "../x", "to": "y"}))
            .await
            .expect_err("traversal must fail");
        assert!(error.to_string().contains(".."), "{error}");
        let error = call_tool(&peer, "file_copy", &json!({"from": "docs", "to": "../escape"}))
            .await
            .expect_err("traversal must fail");
        assert!(error.to_string().contains(".."), "{error}");
        let error = call_tool(&peer, "file_delete", &json!({"path": "../outside"}))
            .await
            .expect_err("traversal must fail");
        assert!(error.to_string().contains(".."), "{error}");

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn file_read_returns_images_and_document_summaries() {
        let ws = temp_workspace();
        let peer = workspace_peer(&ws).await;

        let png = b"\x89PNG\r\n\x1a\nfake-image".to_vec();
        std::fs::write(ws.join("logo.png"), &png).unwrap();
        let output = call_tool_detailed(&peer, "file_read", &json!({"path": "logo.png"}))
            .await
            .unwrap();
        assert!(!output.is_error);
        assert!(output.text.contains("logo.png"), "{}", output.text);
        assert_eq!(output.images.len(), 1);
        assert_eq!(output.images[0].mime, "image/png");
        assert_eq!(
            output.images[0].data,
            base64::engine::general_purpose::STANDARD.encode(&png)
        );

        let docx = make_zip(&[(
            "word/document.xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>\
             <w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>标题</w:t></w:r></w:p>\
             <w:p><w:r><w:t>正文 &amp; 说明</w:t></w:r></w:p>\
             <w:tbl><w:tr><w:tc><w:p><w:r><w:t>列A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>列B</w:t></w:r></w:p></w:tc></w:tr>\
             <w:tr><w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>\
             </w:body></w:document>",
        )]);
        std::fs::write(ws.join("report.docx"), &docx).unwrap();
        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "report.docx"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("# 标题"), "{text}");
        assert!(text.contains("正文 & 说明"), "{text}");
        assert!(text.contains("| 列A | 列B |"), "{text}");
        assert!(text.contains("| 1 | 2 |"), "{text}");

        let pptx = make_zip(&[(
            "ppt/slides/slide1.xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\
             <p:cSld><p:spTree><p:sp><p:txBody>\
             <a:p><a:r><a:t>第一页标题</a:t></a:r></a:p>\
             <a:p><a:r><a:t>要点一</a:t></a:r></a:p>\
             </p:txBody></p:sp></p:spTree></p:cSld></p:sld>",
        )]);
        std::fs::write(ws.join("deck.pptx"), &pptx).unwrap();
        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "deck.pptx"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("第 1 页"), "{text}");
        assert!(text.contains("第一页标题"), "{text}");
        assert!(text.contains("要点一"), "{text}");

        let xlsx = make_zip(&[
            (
                "[Content_Types].xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
                 <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                 <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
                 <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
                 <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>",
            ),
            (
                "_rels/.rels",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>",
            ),
            (
                "xl/workbook.xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
                 <sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>",
            ),
            (
                "xl/worksheets/sheet1.xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>\
                 <row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>名称</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>数量</t></is></c></row>\
                 <row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>苹果</t></is></c><c r=\"B2\"><v>3</v></c></row>\
                 </sheetData></worksheet>",
            ),
        ]);
        std::fs::write(ws.join("data.xlsx"), &xlsx).unwrap();
        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "data.xlsx"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("工作表「Sheet1」"), "{text}");
        assert!(text.contains("苹果"), "{text}");
        assert!(text.contains("3"), "{text}");

        let pdf = sample_pdf("Hello PDF");
        std::fs::write(ws.join("sample.pdf"), &pdf).unwrap();
        let (text, is_error) = call_tool(&peer, "file_read", &json!({"path": "sample.pdf"}))
            .await
            .unwrap();
        assert!(!is_error, "{text}");
        assert!(text.contains("PDF 共 1 页"), "{text}");
        assert!(text.contains("Hello PDF"), "{text}");

        let _ = std::fs::remove_dir_all(&ws);
    }
}
