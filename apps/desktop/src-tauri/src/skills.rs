use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rmcp::handler::server::skill_catalog::SkillCatalog;
use rmcp::model::{
    GetSkillRequestParams, GetSkillResult, ListSkillsResult, PaginatedRequestParams,
    ReadResourceDirectoryRequestParams, ReadResourceDirectoryResult, ReadResourceRequestParams,
    ReadResourceResult, Resource, ResourceContents, Skill, SkillResources,
};
use rmcp::service::{Peer, RequestContext, RoleClient, RoleServer};
use rmcp::ErrorData;

use crate::db::Db;
use crate::error::AppResult;
use crate::models::{truncate_chars, SkillImportResult, SkillInfo, WorkspaceRoot};

pub const KEY_DISABLED_SKILLS: &str = "disabled_skills";
pub const SKILL_TOOL_READ: &str = "skill_read";
pub const SKILL_TOOL_LIST_FILES: &str = "skill_list_files";
const MAX_PROMPT_SKILLS: usize = 40;
const MAX_DESCRIPTION_CHARS: usize = 180;

#[derive(Clone)]
pub struct NamespacedCatalog {
    pub namespace: String,
    /// `global` or `workspace`
    pub source: String,
    pub catalog: Arc<SkillCatalog>,
}

pub type SkillCatalogs = Arc<Vec<NamespacedCatalog>>;

fn sanitize_namespace(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned == label && !cleaned.is_empty() {
        return cleaned;
    }
    // Stable short suffix keeps distinct labels from clashing after sanitizing.
    let mut hash: u64 = 1469598103934665603;
    for byte in label.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    format!("{cleaned}-{:06x}", hash & 0xffffff)
}

pub fn namespaced_uri(namespace: &str, uri: &str) -> String {
    match uri.strip_prefix("skill://") {
        Some(rest) => format!("skill://{namespace}/{rest}"),
        None => uri.to_string(),
    }
}

pub fn split_namespaced_uri(uri: &str) -> Option<(String, String)> {
    let rest = uri.strip_prefix("skill://")?;
    let (namespace, tail) = rest.split_once('/')?;
    Some((namespace.to_string(), format!("skill://{tail}")))
}

pub fn load_catalogs(global_root: &Path, workspace_roots: &[WorkspaceRoot]) -> SkillCatalogs {
    let mut catalogs = Vec::new();
    if global_root.is_dir() {
        match SkillCatalog::from_dir(global_root) {
            Ok(catalog) => catalogs.push(NamespacedCatalog {
                namespace: "global".to_string(),
                source: "global".to_string(),
                catalog: Arc::new(catalog),
            }),
            Err(error) => eprintln!("[openwork] failed to load global skills: {error}"),
        }
    }
    for root in workspace_roots {
        let dir = root.path.join(".openwork").join("skills");
        if !dir.is_dir() {
            continue;
        }
        match SkillCatalog::from_dir(&dir) {
            Ok(catalog) => catalogs.push(NamespacedCatalog {
                namespace: format!("workspace-{}", sanitize_namespace(&root.label)),
                source: "workspace".to_string(),
                catalog: Arc::new(catalog),
            }),
            Err(error) => eprintln!(
                "[openwork] failed to load workspace skills at {}: {error}",
                dir.display()
            ),
        }
    }
    Arc::new(catalogs)
}

fn rewrite_skill_uri(namespace: &str, skill: &mut Skill) {
    skill.uri = namespaced_uri(namespace, &skill.uri);
    if let SkillResources::Files(files) = &mut skill.resources {
        for file in files.iter_mut() {
            file.uri = namespaced_uri(namespace, &file.uri);
        }
    }
}

fn resource_result_text(result: &ReadResourceResult) -> String {
    let mut text = String::new();
    for content in &result.contents {
        let chunk = match content {
            ResourceContents::TextResourceContents { text, .. } => text.clone(),
            ResourceContents::BlobResourceContents { .. } => "（二进制文件，未显示内容）".to_string(),
            _ => String::new(),
        };
        if chunk.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&chunk);
    }
    text
}

fn relative_label(skill_uri: &str, file_uri: &str) -> String {
    match skill_uri.strip_suffix("SKILL.md") {
        Some(base) => file_uri
            .strip_prefix(base)
            .map(str::to_string)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| file_uri.to_string()),
        None => file_uri.to_string(),
    }
}

pub fn disabled_skill_ids(db: &Db) -> HashSet<String> {
    db.get_setting(KEY_DISABLED_SKILLS)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .map(|ids| ids.into_iter().collect())
        .unwrap_or_default()
}

pub fn set_skill_enabled(db: &Db, id: &str, enabled: bool) -> AppResult<()> {
    let mut ids: BTreeSet<String> = disabled_skill_ids(db).into_iter().collect();
    if enabled {
        ids.remove(id);
    } else {
        ids.insert(id.to_string());
    }
    let list: Vec<String> = ids.into_iter().collect();
    db.set_setting(KEY_DISABLED_SKILLS, &serde_json::to_string(&list)?)?;
    Ok(())
}

// ---------- Built-in MCP server skill handlers (SEP-2640) ----------

pub(crate) async fn builtin_list_skills(
    catalogs: &SkillCatalogs,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
) -> Result<ListSkillsResult, ErrorData> {
    let mut out = Vec::new();
    for cat in catalogs.iter() {
        for mut skill in cat.catalog.skills() {
            rewrite_skill_uri(&cat.namespace, &mut skill);
            out.push(skill);
        }
    }
    Ok(ListSkillsResult::with_all_items(out))
}

pub(crate) async fn builtin_get_skill(
    catalogs: &SkillCatalogs,
    request: GetSkillRequestParams,
    _context: RequestContext<RoleServer>,
) -> Result<GetSkillResult, ErrorData> {
    let Some((namespace, original)) = split_namespaced_uri(&request.uri) else {
        return Err(ErrorData::invalid_params(
            format!("unknown skill uri {}", request.uri),
            None,
        ));
    };
    let Some(cat) = catalogs.iter().find(|cat| cat.namespace == namespace) else {
        return Err(ErrorData::invalid_params(
            format!("unknown skill uri {}", request.uri),
            None,
        ));
    };
    cat.catalog.get_skill(&original).map(|mut result| {
        rewrite_skill_uri(&namespace, &mut result.skill);
        result
    })
}

pub(crate) async fn builtin_read_resource(
    catalogs: &SkillCatalogs,
    request: ReadResourceRequestParams,
    _context: RequestContext<RoleServer>,
) -> Result<rmcp::model::ReadResourceResponse, ErrorData> {
    let Some((namespace, original)) = split_namespaced_uri(&request.uri) else {
        return Err(ErrorData::resource_not_found(request.uri, None));
    };
    let Some(cat) = catalogs.iter().find(|cat| cat.namespace == namespace) else {
        return Err(ErrorData::resource_not_found(request.uri, None));
    };
    cat.catalog
        .read_resource(&original)
        .map(Into::into)
        .ok_or_else(|| ErrorData::resource_not_found(request.uri, None))
}

pub(crate) async fn builtin_read_resource_directory(
    catalogs: &SkillCatalogs,
    request: ReadResourceDirectoryRequestParams,
    _context: RequestContext<RoleServer>,
) -> Result<ReadResourceDirectoryResult, ErrorData> {
    let Some((namespace, original)) = split_namespaced_uri(&request.uri) else {
        return Err(ErrorData::invalid_params(
            format!("not a directory: {}", request.uri),
            None,
        ));
    };
    let Some(cat) = catalogs.iter().find(|cat| cat.namespace == namespace) else {
        return Err(ErrorData::invalid_params(
            format!("not a directory: {}", request.uri),
            None,
        ));
    };
    cat.catalog.read_resource_directory(&original)
}

pub(crate) async fn builtin_list_resources(
    catalogs: &SkillCatalogs,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
) -> Result<rmcp::model::ListResourcesResult, ErrorData> {
    let mut resources: Vec<Resource> = Vec::new();
    for cat in catalogs.iter() {
        for mut resource in cat.catalog.resources() {
            resource.uri = namespaced_uri(&cat.namespace, &resource.uri);
            resources.push(resource);
        }
    }
    Ok(rmcp::model::ListResourcesResult::with_all_items(resources))
}

// ---------- Host-side skill registry (prompt injection + skill tools) ----------

#[derive(Clone)]
pub enum SkillBackend {
    Catalog { namespace: String },
    Mcp { peer: Peer<RoleClient> },
}

#[derive(Clone)]
pub struct SkillEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: String,
    pub skill_md_uri: String,
    /// (relative label, resource uri) with SKILL.md first when listed
    pub files: Vec<(String, String)>,
    pub backend: SkillBackend,
}

#[derive(Clone)]
pub struct SkillRegistry {
    pub catalogs: SkillCatalogs,
    pub entries: Vec<SkillEntry>,
    pub disabled: HashSet<String>,
}

impl SkillRegistry {
    pub fn new(catalogs: SkillCatalogs, db: &Db) -> Self {
        let disabled = disabled_skill_ids(db);
        let mut entries = Vec::new();
        for cat in catalogs.iter() {
            for skill in cat.catalog.skills() {
                let original_uri = skill.uri.clone();
                let skill_md_uri = namespaced_uri(&cat.namespace, &original_uri);
                let mut files: Vec<(String, String)> = vec![("SKILL.md".to_string(), skill_md_uri.clone())];
                if let SkillResources::Files(list) = &skill.resources {
                    for file in list {
                        let label = relative_label(&original_uri, &file.uri);
                        if label == "SKILL.md" {
                            continue;
                        }
                        files.push((label, namespaced_uri(&cat.namespace, &file.uri)));
                    }
                }
                entries.push(SkillEntry {
                    id: skill_md_uri.clone(),
                    name: skill.frontmatter.name.clone(),
                    description: skill.frontmatter.description.clone(),
                    source: cat.source.clone(),
                    skill_md_uri,
                    files,
                    backend: SkillBackend::Catalog {
                        namespace: cat.namespace.clone(),
                    },
                });
            }
        }
        Self {
            catalogs,
            entries,
            disabled,
        }
    }

    /// Adds skills served by an external MCP server that declares the skills extension.
    pub async fn add_external_peer(&mut self, server_id: &str, _server_name: &str, peer: Peer<RoleClient>) {
        let Ok(skills) = peer.list_all_skills().await else {
            return;
        };
        for skill in skills {
            let original_uri = skill.uri.clone();
            let id = format!("mcp:{server_id}:{original_uri}");
            let mut files: Vec<(String, String)> = vec![("SKILL.md".to_string(), original_uri.clone())];
            if let SkillResources::Files(list) = &skill.resources {
                for file in list {
                    let label = relative_label(&original_uri, &file.uri);
                    if label == "SKILL.md" {
                        continue;
                    }
                    files.push((label, file.uri.clone()));
                }
            }
            self.entries.push(SkillEntry {
                id,
                name: skill.frontmatter.name.clone(),
                description: skill.frontmatter.description.clone(),
                source: "mcp".to_string(),
                skill_md_uri: original_uri,
                files,
                backend: SkillBackend::Mcp { peer: peer.clone() },
            });
        }
    }

    pub fn infos(&self) -> Vec<SkillInfo> {
        self.entries
            .iter()
            .map(|entry| SkillInfo {
                id: entry.id.clone(),
                name: entry.name.clone(),
                description: entry.description.clone(),
                source: entry.source.clone(),
                enabled: !self.disabled.contains(&entry.id),
            })
            .collect()
    }

    fn find(&self, name: &str) -> Option<&SkillEntry> {
        let target = name.trim().trim_start_matches('/');
        if target.is_empty() {
            return None;
        }
        // Prefer an enabled entry; workspace entries come after global in listing.
        self.entries
            .iter()
            .find(|entry| entry.name == target && !self.disabled.contains(&entry.id))
            .or_else(|| self.entries.iter().find(|entry| entry.name == target))
    }

    fn active_entry(&self, name: &str) -> Result<&SkillEntry, String> {
        let entry = self
            .find(name)
            .ok_or_else(|| format!("未找到技能：{}", name.trim()))?;
        if self.disabled.contains(&entry.id) {
            return Err(format!("技能 {} 已被禁用", entry.name));
        }
        Ok(entry)
    }

    #[cfg(test)]
    pub fn enabled_names(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for entry in &self.entries {
            if self.disabled.contains(&entry.id) || seen.contains(&entry.name) {
                continue;
            }
            seen.insert(entry.name.clone());
            out.push(entry.name.clone());
        }
        out
    }

    pub fn system_prompt_section(&self) -> Option<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for entry in &self.entries {
            if self.disabled.contains(&entry.id) || !seen.insert(entry.name.clone()) {
                continue;
            }
            if lines.len() >= MAX_PROMPT_SKILLS {
                break;
            }
            let description = truncate_chars(entry.description.trim(), MAX_DESCRIPTION_CHARS);
            if description.is_empty() {
                lines.push(format!("- {}", entry.name));
            } else {
                lines.push(format!("- {}：{}", entry.name, description));
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "## 可用技能\n用户消息以「/<技能名>」开头表示明确要求使用该技能。使用技能前先调用 {} 读取完整说明，再按说明执行；需要技能附带文件时先用 {} 查看清单，再用 {} 的 file 参数读取。\n{}",
            SKILL_TOOL_READ,
            SKILL_TOOL_LIST_FILES,
            SKILL_TOOL_READ,
            lines.join("\n")
        ))
    }

    pub async fn read(&self, name: &str, file: Option<&str>) -> Result<String, String> {
        let entry = self.active_entry(name)?;
        let target = match file.map(str::trim).filter(|raw| !raw.is_empty()) {
            None => entry.skill_md_uri.clone(),
            Some(raw) => {
                let normalized = raw
                    .trim_start_matches("./")
                    .replace('\\', "/");
                if normalized.starts_with('/')
                    || normalized
                        .split('/')
                        .any(|part| part == ".." || part.is_empty())
                {
                    return Err("技能文件路径不能越出技能目录".to_string());
                }
                if normalized == "SKILL.md" {
                    entry.skill_md_uri.clone()
                } else {
                    let Some((_, uri)) = entry.files.iter().find(|(label, _)| label == &normalized)
                    else {
                        return Err(format!(
                            "技能 {} 中没有文件 {}；可用文件：{}",
                            entry.name,
                            normalized,
                            entry
                                .files
                                .iter()
                                .map(|(label, _)| label.as_str())
                                .collect::<Vec<_>>()
                                .join("、")
                        ));
                    };
                    uri.clone()
                }
            }
        };
        match &entry.backend {
            SkillBackend::Catalog { namespace } => {
                let Some((_, original)) = split_namespaced_uri(&target) else {
                    return Err("技能资源路径无效".to_string());
                };
                let Some(cat) = self.catalogs.iter().find(|cat| &cat.namespace == namespace) else {
                    return Err("技能目录已不可用".to_string());
                };
                let result = cat
                    .catalog
                    .read_resource(&original)
                    .ok_or_else(|| format!("无法读取技能 {}", entry.name))?;
                Ok(resource_result_text(&result))
            }
            SkillBackend::Mcp { peer } => {
                let result = peer
                    .read_resource(ReadResourceRequestParams::new(target))
                    .await
                    .map_err(|error| format!("读取外部技能失败：{error}"))?;
                Ok(resource_result_text(&result))
            }
        }
    }

    pub fn list_files(&self, name: &str) -> Result<String, String> {
        let entry = self.active_entry(name)?;
        let mut lines: Vec<String> = entry
            .files
            .iter()
            .map(|(label, _)| format!("- {label}"))
            .collect();
        lines.sort();
        Ok(format!(
            "技能 {} 的文件（最大 {} 字节/文件）：\n{}",
            entry.name,
            crate::mcp::MAX_READ_BYTES,
            lines.join("\n")
        ))
    }

}

/// Skill tool definitions exposed to the model (host-executed).
pub fn skill_tool_definitions() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "type": "function",
            "function": {
                "name": SKILL_TOOL_READ,
                "description": "读取已安装技能的说明文档（SKILL.md）或技能目录内的附带文件。使用技能前先调用本工具。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "技能名称（来自可用技能列表）"},
                        "file": {"type": "string", "description": "可选，技能目录内的相对文件路径，例如 references/style.md"}
                    },
                    "required": ["name"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": SKILL_TOOL_LIST_FILES,
                "description": "列出某个技能目录内的文件清单。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "技能名称"}
                    },
                    "required": ["name"]
                }
            }
        }),
    ]
}

fn copy_skill_dir(source: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            copy_skill_dir(&entry.path(), &target.join(&name))?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), target.join(&name))?;
        }
    }
    Ok(())
}

/// Copies one or more `<name>/SKILL.md` folders into the global skills root.
pub fn import_skill_folders(skills_root: &Path, paths: &[String]) -> AppResult<SkillImportResult> {
    std::fs::create_dir_all(skills_root)?;
    let root = skills_root.canonicalize()?;
    let mut result = SkillImportResult {
        imported: Vec::new(),
        skipped: Vec::new(),
        errors: Vec::new(),
    };
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let source = match PathBuf::from(trimmed).canonicalize() {
            Ok(path) => path,
            Err(error) => {
                result.errors.push(format!("无法访问 {trimmed}：{error}"));
                continue;
            }
        };
        if !source.is_dir() {
            result.errors.push(format!("不是文件夹：{trimmed}"));
            continue;
        }
        if !source.join("SKILL.md").is_file() {
            result
                .errors
                .push(format!("文件夹缺少 SKILL.md：{trimmed}"));
            continue;
        }
        if source.starts_with(&root) {
            result.skipped.push(trimmed.to_string());
            continue;
        }
        let Some(name) = source
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .filter(|value| !value.is_empty())
        else {
            result.errors.push(format!("文件夹名称无效：{trimmed}"));
            continue;
        };
        if name.starts_with('.') {
            result.errors.push(format!("文件夹名称不能以 . 开头：{name}"));
            continue;
        }
        let target = root.join(&name);
        if target.exists() {
            result.errors.push(format!("已存在同名技能：{name}"));
            continue;
        }
        if let Err(error) = copy_skill_dir(&source, &target) {
            let _ = std::fs::remove_dir_all(&target);
            result.errors.push(format!("导入 {name} 失败：{error}"));
            continue;
        }
        let valid = SkillCatalog::from_dir(&root)
            .map(|catalog| catalog.skills().iter().any(|skill| skill.name() == name))
            .unwrap_or(false);
        if !valid {
            let _ = std::fs::remove_dir_all(&target);
            result.errors.push(format!(
                "技能 {name} 无效：SKILL.md 需要 frontmatter（name 与文件夹名一致，且包含 description）"
            ));
            continue;
        }
        result.imported.push(name);
    }
    Ok(result)
}

/// Creates the global skills directory if missing and returns its path.
pub fn ensure_global_skills_dir(app_data_dir: &Path) -> PathBuf {
    let dir = app_data_dir.join("skills");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openwork-skill-test-{prefix}-{}", crate::models::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_skill(root: &Path, name: &str, description: &str, body: &str) {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("references")).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n\n{body}\n"),
        )
        .unwrap();
        std::fs::write(dir.join("references").join("guide.md"), "guide content").unwrap();
    }

    #[tokio::test]
    async fn catalog_registry_reads_skill_and_files() {
        let root = temp_dir("read");
        write_skill(&root, "weekly-report", "写周报", "# 步骤\n先收集要点");
        let catalogs = load_catalogs(&root, &[]);
        let db = Db::open_in_memory().unwrap();
        let registry = SkillRegistry::new(catalogs, &db);
        assert_eq!(registry.enabled_names(), vec!["weekly-report".to_string()]);
        let prompt = registry.system_prompt_section().unwrap();
        assert!(prompt.contains("weekly-report"));
        assert!(prompt.contains("写周报"));

        let body = registry.read("weekly-report", None).await.unwrap();
        assert!(body.contains("先收集要点"));
        let file = registry.read("weekly-report", Some("references/guide.md")).await.unwrap();
        assert_eq!(file, "guide content");
        let listed = registry.list_files("weekly-report").unwrap();
        assert!(listed.contains("references/guide.md"));
        assert!(listed.contains("SKILL.md"));
        let error = registry
            .read("weekly-report", Some("../secret.txt"))
            .await
            .unwrap_err();
        assert!(error.contains("越出"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn disable_skill_filters_prompt_and_read() {
        let root = temp_dir("disable");
        write_skill(&root, "weekly-report", "写周报", "body");
        let db = Db::open_in_memory().unwrap();
        let catalogs = load_catalogs(&root, &[]);
        let registry = SkillRegistry::new(catalogs.clone(), &db);
        let id = registry.entries[0].id.clone();
        set_skill_enabled(&db, &id, false).unwrap();
        let registry = SkillRegistry::new(catalogs, &db);
        assert!(registry.enabled_names().is_empty());
        assert!(registry.system_prompt_section().is_none());
        let error = registry.read("weekly-report", None).await.unwrap_err();
        assert!(error.contains("禁用"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn import_skill_folders_copies_and_validates() {
        let root = temp_dir("import-root");
        let source_parent = temp_dir("import-source");
        write_skill(&source_parent, "weekly-report", "写周报", "body");
        let source = source_parent.join("weekly-report");
        let result = import_skill_folders(&root, &[source.to_string_lossy().to_string()]).unwrap();
        assert_eq!(result.imported, vec!["weekly-report".to_string()]);
        assert!(result.errors.is_empty());
        assert!(root.join("weekly-report").join("references").join("guide.md").is_file());
        // Importing again reports a duplicate instead of overwriting.
        let again = import_skill_folders(&root, &[source.to_string_lossy().to_string()]).unwrap();
        assert!(again.imported.is_empty());
        assert!(again.errors[0].contains("同名"));
        // Folder without SKILL.md is rejected.
        let bad_parent = temp_dir("import-bad");
        let bad = bad_parent.join("not-a-skill");
        std::fs::create_dir_all(&bad).unwrap();
        let bad_result = import_skill_folders(&root, &[bad.to_string_lossy().to_string()]).unwrap();
        assert!(bad_result.errors[0].contains("SKILL.md"));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&source_parent);
        let _ = std::fs::remove_dir_all(&bad_parent);
    }

    #[tokio::test]
    async fn workspace_skill_namespaces_do_not_collide() {
        let global = temp_dir("global");
        let workspace = temp_dir("workspace");
        write_skill(&global, "alpha", "global alpha", "global body");
        write_skill(&workspace.join(".openwork").join("skills"), "beta", "workspace beta", "ws body");
        let roots = vec![WorkspaceRoot {
            label: "docs".to_string(),
            path: workspace.clone(),
        }];
        let catalogs = load_catalogs(&global, &roots);
        let db = Db::open_in_memory().unwrap();
        let registry = SkillRegistry::new(catalogs, &db);
        let mut names = registry.enabled_names();
        names.sort();
        assert_eq!(names, vec!["alpha".to_string(), "beta".to_string()]);
        assert!(registry.entries.iter().any(|e| e.source == "workspace"));
        assert!(registry.read("beta", None).await.unwrap().contains("ws body"));
        let _ = std::fs::remove_dir_all(&global);
        let _ = std::fs::remove_dir_all(&workspace);
    }
}
