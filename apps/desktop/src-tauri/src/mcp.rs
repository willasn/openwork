use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use rmcp::{
    ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolRequestParams, ContentBlock, GetSkillRequestParams, GetSkillResult,
        ListSkillsResult, PaginatedRequestParams, ReadResourceDirectoryRequestParams,
        ReadResourceDirectoryResult, ReadResourceRequestParams, ReadResourceResponse,
        ServerCapabilities, ServerConfig,
    },
    schemars,
    service::{Peer, RequestContext},
    tool, tool_handler, tool_router,
};
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::models::{ToolInfo, WorkspaceRoot};
use crate::skills::{self, SkillCatalogs};

pub(crate) type WorkspaceDirs = Arc<RwLock<Vec<WorkspaceRoot>>>;

pub(crate) const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;
const MAX_OUTPUT_CHARS: usize = 40_000;
const MAX_LIST_ENTRIES: usize = 200;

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
    #[schemars(description = "起始行号（从 1 开始，可选）")]
    pub start_line: Option<u32>,
    #[serde(default)]
    #[schemars(description = "结束行号（含，可选）")]
    pub end_line: Option<u32>,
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

#[derive(Clone)]
pub struct BuiltinMcp {
    workspace: WorkspaceDirs,
    skill_catalogs: SkillCatalogs,
    tool_router: ToolRouter<Self>,
}

fn tool_err(message: impl Into<String>) -> ErrorData {
    ErrorData::internal_error(message.into(), None)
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

    #[tool(description = "读取工作区中的 UTF-8 文本文件。可指定起止行号分段读取；文件最大 2MB。")]
    fn file_read(&self, Parameters(req): Parameters<FileReadRequest>) -> Result<String, ErrorData> {
        let (path, relative) = self.resolve_existing(&req.path).map_err(tool_err)?;
        let meta =
            std::fs::metadata(&path).map_err(|e| tool_err(format!("无法读取文件信息：{e}")))?;
        if !meta.is_file() {
            return Err(tool_err(format!("不是文件：{}", req.path)));
        }
        if meta.len() > MAX_READ_BYTES {
            return Err(tool_err(format!(
                "文件过大（{} 字节），单次读取上限为 {MAX_READ_BYTES} 字节",
                meta.len()
            )));
        }
        let content = std::fs::read_to_string(&path)
            .map_err(|e| tool_err(format!("仅支持 UTF-8 文本文件：{e}")))?;
        let result = match (req.start_line, req.end_line) {
            (None, None) => content,
            (start, end) => {
                let lines: Vec<&str> = content.lines().collect();
                let start = start.unwrap_or(1).max(1) as usize;
                let end = end.unwrap_or(lines.len() as u32) as usize;
                if start > lines.len() {
                    return Ok(format!(
                        "文件 {relative} 共 {} 行，起始行超出范围",
                        lines.len()
                    ));
                }
                let end = end.min(lines.len());
                if end < start {
                    return Err(tool_err("结束行号不能小于起始行号"));
                }
                lines[start - 1..end].join("\n")
            }
        };
        if result.chars().count() > MAX_OUTPUT_CHARS {
            let truncated: String = result.chars().take(MAX_OUTPUT_CHARS).collect();
            return Ok(format!("{truncated}\n…（输出已截断）"));
        }
        Ok(result)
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
            "OpenWork 内置本地工具：文件读写、需审批的终端执行、联网搜索与网页正文读取，仅限当前工作区。",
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

/// Calls a tool through the in-process MCP client. Returns `(text, is_error)`.
pub async fn call_tool(
    peer: &Peer<RoleClient>,
    name: &str,
    arguments: &Value,
) -> AppResult<(String, bool)> {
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
    for block in &result.content {
        if let ContentBlock::Text(content) = block {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&content.text);
        }
    }
    if text.is_empty()
        && let Some(structured) = &result.structured_content
    {
        text = serde_json::to_string_pretty(structured)?;
    }
    Ok((text, result.is_error.unwrap_or(false)))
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
        assert_eq!(text, "docs readme");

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
}
