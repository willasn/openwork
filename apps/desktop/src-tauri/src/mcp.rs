use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use rmcp::{
    ErrorData, RoleClient, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolRequestParams, ContentBlock, ServerCapabilities, ServerConfig},
    schemars,
    service::Peer,
    tool, tool_handler, tool_router,
};
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::models::ToolInfo;

const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
const MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;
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

#[derive(Clone)]
pub struct BuiltinMcp {
    workspace: Arc<RwLock<PathBuf>>,
    tool_router: ToolRouter<Self>,
}

fn tool_err(message: impl Into<String>) -> ErrorData {
    ErrorData::internal_error(message.into(), None)
}

impl BuiltinMcp {
    pub fn new(workspace: Arc<RwLock<PathBuf>>) -> Self {
        Self {
            workspace,
            tool_router: Self::tool_router(),
        }
    }

    fn workspace_root(&self) -> Result<PathBuf, String> {
        let root = self
            .workspace
            .read()
            .map_err(|_| "工作区状态不可用".to_string())?
            .clone();
        let canonical = root
            .canonicalize()
            .map_err(|e| format!("工作区目录不可用：{e}"))?;
        if !canonical.is_dir() {
            return Err("工作区路径不是目录".to_string());
        }
        Ok(canonical)
    }

    fn resolve_existing(&self, relative: &str) -> Result<(PathBuf, String), String> {
        let root = self.workspace_root()?;
        let input = relative.trim();
        if input.is_empty() {
            return Err("路径不能为空".to_string());
        }
        let candidate = Path::new(input);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
        };
        let canonical = joined
            .canonicalize()
            .map_err(|e| format!("无法访问 {input}：{e}"))?;
        if !canonical.starts_with(&root) {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        let relative = canonical
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| ".".to_string());
        Ok((canonical, relative))
    }

    fn resolve_for_write(&self, relative: &str) -> Result<(PathBuf, String), String> {
        let root = self.workspace_root()?;
        let input = relative.trim();
        if input.is_empty() {
            return Err("路径不能为空".to_string());
        }
        let candidate = Path::new(input);
        if candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err("路径不能包含 ..".to_string());
        }
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            root.join(candidate)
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
        if !canonical_parent.starts_with(&root) {
            return Err(format!("路径超出工作区范围：{input}"));
        }
        let target = canonical_parent.join(file_name);
        if target.exists() {
            let canonical_target = target
                .canonicalize()
                .map_err(|e| format!("无法访问目标文件：{e}"))?;
            if !canonical_target.starts_with(&root) {
                return Err(format!("路径超出工作区范围：{input}"));
            }
            if canonical_target.is_dir() {
                return Err(format!("目标是目录，无法写入：{input}"));
            }
        }
        let relative = target
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| input.to_string());
        Ok((target, relative))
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
        let root = self.workspace_root().map_err(tool_err)?;
        let rel = req.path.unwrap_or_else(|| ".".to_string());
        let (dir, display) = self.resolve_existing(&rel).map_err(tool_err)?;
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
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for BuiltinMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "OpenWork 内置本地工具：文件读写与需审批的终端执行，仅限当前工作区。",
        )
    }
}

/// Starts the built-in MCP server and client over an in-process duplex pipe.
/// Everything stays inside the single Rust process — no stdio, no extra binary.
pub async fn start_builtin_mcp(workspace: Arc<RwLock<PathBuf>>) -> AppResult<Peer<RoleClient>> {
    let server = BuiltinMcp::new(workspace);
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
        let workspace = Arc::new(RwLock::new(ws.clone()));
        let peer = start_builtin_mcp(workspace).await.unwrap();

        let tools = list_tools(&peer).await.unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"file_list"));
        assert!(names.contains(&"file_read"));
        assert!(names.contains(&"file_write"));
        assert!(names.contains(&"terminal_run"));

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

        let _ = std::fs::remove_dir_all(&ws);
    }
}
