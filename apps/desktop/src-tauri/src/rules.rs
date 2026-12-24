use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{ConfigStore, CustomRuleProvider};
use crate::error::{AppError, AppResult};
use crate::models::{truncate_chars, RuleBrief, WorkspaceRoot};

pub const RULE_TOOL_READ: &str = "rule_read";
pub const MEMORY_TOOL: &str = "memory";
pub const MAX_RULE_CHARS: usize = 6_000;
pub const MAX_ALWAYS_CHARS: usize = 12_000;
pub const MAX_MEMORY_BYTES: usize = 8 * 1024;
pub const MEMORY_SUMMARY_CHARS: usize = 1_500;
const MAX_RULE_FILE_BYTES: u64 = 256 * 1024;
const MAX_RULES_PER_ROOT: usize = 200;

/// Built-in rule dialects. One workspace binds one or more providers.
pub const PROVIDERS: &[(&str, &str, &str)] = &[
    ("openwork", "OpenWork", ".openwork/rules"),
    ("trae", "Trae", ".trae/rules"),
    ("qoder", "Qoder", ".qoder/rules"),
    ("opencode", "OpenCode", ".opencode/rules"),
    ("codebuddy", "CodeBuddy", ".codebuddy/rules/project-rules"),
    ("claude", "Claude Code", ".claude/rules"),
    ("dsh", "DSH", ".dsh/rules"),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: String,
    pub label: String,
    pub directory: String,
    #[serde(default)]
    pub custom: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRuleProviderInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub path: String,
}

fn provider_infos_with(custom: &[CustomRuleProvider]) -> Vec<ProviderInfo> {
    let mut out: Vec<ProviderInfo> = PROVIDERS
        .iter()
        .map(|(id, label, dir)| ProviderInfo {
            id: (*id).to_string(),
            label: (*label).to_string(),
            directory: (*dir).to_string(),
            custom: false,
        })
        .collect();
    for item in custom {
        out.push(ProviderInfo {
            id: item.id.clone(),
            label: item.name.clone(),
            directory: item.path.clone(),
            custom: true,
        });
    }
    out
}

pub fn provider_infos(config: &ConfigStore) -> Vec<ProviderInfo> {
    let custom = config.custom_rule_providers().unwrap_or_default();
    provider_infos_with(&custom)
}

pub fn normalize_provider(raw: &str, specs: &[ProviderInfo]) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(spec) = specs.iter().find(|spec| spec.id == trimmed) {
        return Some(spec.id.clone());
    }
    let lowered = trimmed.to_ascii_lowercase();
    specs
        .iter()
        .find(|spec| !spec.custom && spec.id == lowered)
        .map(|spec| spec.id.clone())
}

pub fn normalize_providers(raw: &[String], specs: &[ProviderInfo]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        if let Some(id) = normalize_provider(item, specs) {
            if !out.iter().any(|existing| existing == &id) {
                out.push(id);
            }
        }
    }
    out
}

pub fn providers_from_storage(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in raw.split(',') {
        let trimmed = item.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn providers_to_storage(providers: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for item in providers {
        let trimmed = item.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out.join(",")
}

pub fn provider_label(specs: &[ProviderInfo], id: &str) -> String {
    specs
        .iter()
        .find(|spec| spec.id == id)
        .map(|spec| spec.label.clone())
        .unwrap_or_else(|| "OpenWork".to_string())
}

pub fn provider_dir(specs: &[ProviderInfo], id: &str) -> String {
    specs
        .iter()
        .find(|spec| spec.id == id)
        .map(|spec| spec.directory.clone())
        .unwrap_or_else(|| ".openwork/rules".to_string())
}

pub fn detect_providers(roots: &[WorkspaceRoot], specs: &[ProviderInfo]) -> Vec<String> {
    specs
        .iter()
        .filter(|spec| roots.iter().any(|root| root.path.join(&spec.directory).exists()))
        .map(|spec| spec.id.clone())
        .collect()
}

pub fn normalize_custom_provider_path(raw: &str) -> AppResult<String> {
    let mut cleaned = raw.trim().replace('\\', "/");
    while let Some(rest) = cleaned.strip_prefix("./") {
        cleaned = rest.to_string();
    }
    let segments: Vec<&str> = cleaned.split('/').filter(|seg| !seg.is_empty()).collect();
    if segments.is_empty() {
        return Err(AppError::msg("请输入规则目录或文件路径"));
    }
    if segments.iter().any(|seg| {
        *seg == "."
            || *seg == ".."
            || seg.chars().any(|ch| {
                ch.is_control() || matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|')
            })
    }) {
        return Err(AppError::msg("规则路径需为工作区内的相对路径"));
    }
    Ok(segments.join("/"))
}

fn is_rule_file_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".mdc")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTrigger {
    Always,
    Glob,
    ModelDecision,
    Manual,
}

impl RuleTrigger {
    pub fn as_str(&self) -> &'static str {
        match self {
            RuleTrigger::Always => "always",
            RuleTrigger::Glob => "glob",
            RuleTrigger::ModelDecision => "model_decision",
            RuleTrigger::Manual => "manual",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "always_on" | "always" | "alwayson" => Some(RuleTrigger::Always),
            "glob" | "globs" | "paths" => Some(RuleTrigger::Glob),
            "model_decision" | "modeldecision" | "model" => Some(RuleTrigger::ModelDecision),
            "manual" => Some(RuleTrigger::Manual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuleDoc {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub source: String,
    pub label: String,
    pub scope: String,
    pub root_label: Option<String>,
    pub root_path: Option<PathBuf>,
    pub rel_path: String,
    pub path: PathBuf,
    pub trigger: RuleTrigger,
    pub globs: Vec<String>,
    pub description: String,
    pub content: String,
    pub raw: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub source: String,
    pub label: String,
    pub scope: String,
    pub root_label: Option<String>,
    pub rel_path: String,
    pub trigger: String,
    pub globs: Vec<String>,
    pub description: String,
    pub enabled: bool,
    pub raw: String,
    pub truncated: bool,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    pub scope: String,
    pub root_label: Option<String>,
    pub path: String,
    pub content: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesState {
    pub provider: String,
    pub providers: Vec<ProviderInfo>,
    pub detected: Vec<String>,
    pub rules: Vec<RuleView>,
    pub memory: Vec<MemoryView>,
    pub manual_rules: Vec<RuleBrief>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRuleInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMemoryInput {
    pub scope: String,
    #[serde(default)]
    pub root_label: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

// ---------- frontmatter parsing ----------

#[derive(Debug, Default, Clone)]
struct Frontmatter {
    values: BTreeMap<String, Vec<String>>,
}

impl Frontmatter {
    fn get(&self, keys: &[&str]) -> Option<&str> {
        keys.iter()
            .find_map(|key| self.values.get(*key).and_then(|values| values.first()))
            .map(|value| value.as_str())
    }

    fn list(&self, keys: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for key in keys {
            if let Some(values) = self.values.get(*key) {
                for value in values {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_string());
                    }
                }
            }
        }
        out
    }

    fn bool(&self, keys: &[&str]) -> Option<bool> {
        self.get(keys).and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Some(true),
            "false" | "no" | "off" | "0" => Some(false),
            _ => None,
        })
    }
}

fn strip_quotes(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        if (bytes[0] == b'"' && bytes[trimmed.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[trimmed.len() - 1] == b'\'')
        {
            return trimmed[1..trimmed.len() - 1].to_string();
        }
    }
    trimmed.to_string()
}

fn parse_inline_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        trimmed[1..trimmed.len() - 1]
            .split(',')
            .map(strip_quotes)
            .filter(|item| !item.is_empty())
            .collect()
    } else {
        let value = strip_quotes(trimmed);
        if value.is_empty() {
            Vec::new()
        } else {
            vec![value]
        }
    }
}

fn split_lines_normalized(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_string)
        .collect()
}

fn parse_frontmatter(raw: &str) -> (Frontmatter, String) {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines = split_lines_normalized(raw);
    if lines.first().map(String::as_str) != Some("---") {
        return (Frontmatter::default(), text.trim().to_string());
    }
    let Some(end) = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| matches!(line.trim(), "---" | "..."))
        .map(|(index, _)| index)
    else {
        return (Frontmatter::default(), text.trim().to_string());
    };
    let mut fm = Frontmatter::default();
    let mut current_key: Option<String> = None;
    for line in &lines[1..end] {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            if let Some(key) = &current_key {
                let value = strip_quotes(item);
                if !value.is_empty() {
                    fm.values.entry(key.clone()).or_default().push(value);
                }
            }
            continue;
        }
        if trimmed == "-" {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            if value.is_empty() {
                fm.values.entry(key.clone()).or_default();
            } else {
                fm.values.insert(key.clone(), parse_inline_list(value));
            }
            current_key = Some(key);
        }
    }
    let body = lines
        .get(end + 1..)
        .map(|rest| rest.join("\n"))
        .unwrap_or_default();
    (fm, body.trim().to_string())
}

fn resolve_rule_meta(provider: &str, fm: &Frontmatter) -> (RuleTrigger, Vec<String>, String) {
    let globs = fm.list(&["globs", "glob", "paths"]);
    let description = fm
        .get(&["description"])
        .unwrap_or("")
        .trim()
        .to_string();
    let always_apply = fm.bool(&["alwaysapply", "always_apply"]);
    if let Some(raw) = fm.get(&["trigger"]) {
        if let Some(trigger) = RuleTrigger::parse(raw) {
            let trigger = if trigger == RuleTrigger::Glob && globs.is_empty() {
                RuleTrigger::Always
            } else {
                trigger
            };
            return (trigger, globs, description);
        }
    }
    let trigger = match provider {
        "trae" | "codebuddy" => {
            if always_apply == Some(true) {
                RuleTrigger::Always
            } else if !globs.is_empty() {
                RuleTrigger::Glob
            } else if !description.is_empty() {
                RuleTrigger::ModelDecision
            } else if always_apply == Some(false) {
                RuleTrigger::Manual
            } else {
                RuleTrigger::Always
            }
        }
        _ => {
            if always_apply == Some(true) {
                RuleTrigger::Always
            } else if always_apply == Some(false) {
                RuleTrigger::Manual
            } else if !globs.is_empty() {
                RuleTrigger::Glob
            } else {
                RuleTrigger::Always
            }
        }
    };
    (trigger, globs, description)
}

// ---------- glob matching ----------

fn expand_braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_string()];
    };
    let Some(close_rel) = pattern[open..].find('}') else {
        return vec![pattern.to_string()];
    };
    let close = open + close_rel;
    let mut out = Vec::new();
    for option in pattern[open + 1..close].split(',') {
        let candidate = format!("{}{}{}", &pattern[..open], option.trim(), &pattern[close + 1..]);
        out.extend(expand_braces(&candidate));
        if out.len() >= 16 {
            break;
        }
    }
    out
}

pub fn glob_matches(pattern: &str, rel_path: &str) -> bool {
    let rel = rel_path
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string();
    if rel.is_empty() {
        return false;
    }
    let options = glob::MatchOptions {
        case_sensitive: !cfg!(windows),
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    for expanded in expand_braces(&pattern.replace('\\', "/")) {
        let mut pat = expanded.trim().trim_start_matches("./").to_string();
        if pat.is_empty() {
            continue;
        }
        let anchored = pat.starts_with('/');
        pat = pat.trim_start_matches('/').to_string();
        if pat.ends_with('/') {
            pat.push_str("**");
        }
        let Ok(compiled) = glob::Pattern::new(&pat) else {
            continue;
        };
        if !anchored && !pat.contains('/') {
            let base = rel.rsplit('/').next().unwrap_or(rel.as_str());
            if compiled.matches_with(base, options) {
                return true;
            }
        } else {
            if compiled.matches_with(&rel, options) {
                return true;
            }
            if let Some(rest) = pat.strip_prefix("**/") {
                if let Ok(compiled_rest) = glob::Pattern::new(rest) {
                    if compiled_rest.matches_with(&rel, options) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

// ---------- rule discovery ----------

fn matches_ext(name: &str, exts: &[&str]) -> bool {
    exts.iter().any(|ext| {
        name.to_ascii_lowercase()
            .ends_with(&format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase()))
    })
}

fn find_root_file(root: &Path, target: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().eq_ignore_ascii_case(target))
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    matches.sort();
    matches.into_iter().next()
}

pub fn has_agents(roots: &[WorkspaceRoot]) -> bool {
    roots
        .iter()
        .any(|root| find_root_file(&root.path, "AGENTS.md").is_some())
}

fn walk_rule_dir(dir: &Path, exts: &[&str], depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk_rule_dir(&path, exts, depth + 1, max_depth, out);
        } else if path.is_file() && matches_ext(&name, exts) {
            out.push(path);
        }
    }
}

fn provider_exts(provider: &str) -> &'static [&'static str] {
    match provider {
        "codebuddy" => &["mdc", "md"],
        _ => &["md"],
    }
}

fn provider_walk_depth(provider: &str) -> usize {
    match provider {
        "trae" => 3,
        "codebuddy" => 3,
        "claude" => 2,
        _ => 4,
    }
}

fn relative_display(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn rule_id(scope: &str, path: &Path) -> String {
    format!("rule:{scope}:{}", path.to_string_lossy())
}

fn read_rule_doc(
    path: &Path,
    provider: &str,
    source: &str,
    scope: &str,
    root: Option<&WorkspaceRoot>,
    base_dir: &Path,
    specs: &[ProviderInfo],
) -> Option<RuleDoc> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_RULE_FILE_BYTES {
        return None;
    }
    let raw = std::fs::read_to_string(path).ok()?;
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let (fm, body) = parse_frontmatter(&raw);
    let (trigger, globs, description) = resolve_rule_meta(provider, &fm);
    let file_name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    let name = path
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| file_name.clone());
    let label = if source == "agents" {
        "AGENTS.md".to_string()
    } else if scope == "global" {
        format!("{} · 全局", provider_label(specs, source))
    } else {
        provider_label(specs, source)
    };
    let truncated = body.chars().count() > MAX_RULE_CHARS;
    let rel = relative_display(path, base_dir);
    let portable_id = match scope {
        "global" => format!("rule:global:{rel}"),
        "workspace" => format!(
            "rule:workspace:{}:{rel}",
            root.map(|item| item.label.as_str()).unwrap_or("")
        ),
        _ => rule_id(scope, &canonical),
    };
    Some(RuleDoc {
        id: portable_id,
        name,
        file_name,
        source: source.to_string(),
        label,
        scope: scope.to_string(),
        root_label: root.map(|root| root.label.clone()),
        root_path: root.map(|root| root.path.clone()),
        rel_path: relative_display(path, base_dir),
        path: canonical,
        trigger,
        globs,
        description,
        content: body,
        raw,
        truncated,
    })
}

fn strip_jsonc_comments(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut index = 0;
    let mut in_string = false;
    while index < chars.len() {
        let ch = chars[index];
        if in_string {
            out.push(ch);
            if ch == '\\' && index + 1 < chars.len() {
                out.push(chars[index + 1]);
                index += 2;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            index += 1;
            continue;
        }
        if ch == '/' && index + 1 < chars.len() && chars[index + 1] == '/' {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if ch == '/' && index + 1 < chars.len() && chars[index + 1] == '*' {
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            index = (index + 2).min(chars.len());
            continue;
        }
        out.push(ch);
        index += 1;
    }
    let without_comments = out;
    // Remove trailing commas before } or ] which JSONC allows.
    let mut cleaned = String::with_capacity(without_comments.len());
    let bytes: Vec<char> = without_comments.chars().collect();
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        let ch = bytes[i];
        if in_str {
            cleaned.push(ch);
            if ch == '\\' && i + 1 < bytes.len() {
                cleaned.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            cleaned.push(ch);
            i += 1;
            continue;
        }
        if ch == ',' {
            let mut lookahead = i + 1;
            while lookahead < bytes.len() && bytes[lookahead].is_whitespace() {
                lookahead += 1;
            }
            if lookahead < bytes.len() && matches!(bytes[lookahead], '}' | ']') {
                i += 1;
                continue;
            }
        }
        cleaned.push(ch);
        i += 1;
    }
    cleaned
}

fn load_opencode_instructions(
    root: &WorkspaceRoot,
    specs: &[ProviderInfo],
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<RuleDoc>,
) {
    for name in ["opencode.json", "opencode.jsonc"] {
        let Some(config_path) = find_root_file(&root.path, name) else {
            continue;
        };
        let Ok(raw) = std::fs::read_to_string(&config_path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&strip_jsonc_comments(&raw)) else {
            continue;
        };
        let Some(items) = value.get("instructions").and_then(Value::as_array) else {
            continue;
        };
        for item in items.iter().filter_map(Value::as_str) {
            let entry = item.trim();
            if entry.is_empty()
                || entry.starts_with("http://")
                || entry.starts_with("https://")
                || entry.starts_with("~/")
            {
                continue;
            }
            let joined = if Path::new(entry).is_absolute() {
                PathBuf::from(entry)
            } else {
                root.path.join(entry.trim_start_matches("./"))
            };
            let candidates: Vec<PathBuf> = if entry.contains(['*', '?', '[', '{']) {
                glob::glob(&joined.to_string_lossy())
                    .map(|paths| paths.flatten().collect())
                    .unwrap_or_default()
            } else {
                vec![joined]
            };
            for candidate in candidates {
                if !candidate.is_file() {
                    continue;
                }
                let canonical = candidate.canonicalize().unwrap_or(candidate.clone());
                if !canonical.starts_with(&root.path) || !seen.insert(canonical.clone()) {
                    continue;
                }
                if let Some(doc) = read_rule_doc(
                    &canonical,
                    "opencode",
                    "opencode",
                    "workspace",
                    Some(root),
                    &root.path,
                    specs,
                ) {
                    out.push(doc);
                }
            }
        }
    }
}

pub struct RuleRegistry {
    pub provider: String,
    pub providers: Vec<String>,
    pub rules: Vec<RuleDoc>,
    disabled: HashSet<String>,
    specs: Vec<ProviderInfo>,
}

impl RuleRegistry {
    pub fn load(
        roots: &[WorkspaceRoot],
        user_rules_root: &Path,
        providers: &[String],
        include_agents: bool,
        config: &ConfigStore,
    ) -> Self {
        let custom = config.custom_rule_providers().unwrap_or_default();
        let specs = provider_infos_with(&custom);
        let providers = normalize_providers(providers, &specs);
        let provider = providers
            .first()
            .cloned()
            .unwrap_or_else(|| "openwork".to_string());
        let mut disabled = config.disabled_rule_ids().unwrap_or_default();
        let mut rules: Vec<RuleDoc> = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();

        // Global user-level rules always apply, before project rules.
        if user_rules_root.is_dir() {
            let mut files = Vec::new();
            walk_rule_dir(user_rules_root, &["md"], 0, 2, &mut files);
            for path in files.into_iter().take(MAX_RULES_PER_ROOT) {
                let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
                if !seen.insert(canonical.clone()) {
                    continue;
                }
                if let Some(doc) = read_rule_doc(
                    &path,
                    "openwork",
                    "openwork",
                    "global",
                    None,
                    user_rules_root,
                    &specs,
                ) {
                    rules.push(doc);
                }
            }
        }

        for root in roots {
            if include_agents {
                if let Some(agents) = find_root_file(&root.path, "AGENTS.md") {
                    let canonical = agents.canonicalize().unwrap_or_else(|_| agents.clone());
                    if seen.insert(canonical.clone()) {
                        if let Some(doc) = read_rule_doc(
                            &agents,
                            "agents",
                            "agents",
                            "workspace",
                            Some(root),
                            &root.path,
                            &specs,
                        ) {
                            rules.push(doc);
                        }
                    }
                }
            }

            for provider in providers.iter() {
                let leaf = provider.as_str();
                let Some(spec) = specs.iter().find(|spec| spec.id == leaf) else {
                    continue;
                };
                let mut provider_files = Vec::new();
                if spec.custom {
                    let target = root.path.join(&spec.directory);
                    if target.is_file() {
                        provider_files.push(target);
                    } else if target.is_dir() {
                        walk_rule_dir(&target, &["md", "mdc"], 0, 4, &mut provider_files);
                    }
                } else {
                    let dir = root.path.join(&spec.directory);
                    if dir.is_dir() {
                        walk_rule_dir(
                            &dir,
                            provider_exts(leaf),
                            0,
                            provider_walk_depth(leaf),
                            &mut provider_files,
                        );
                    }
                    if leaf == "claude" {
                        if let Some(file) = find_root_file(&root.path, "CLAUDE.md") {
                            provider_files.push(file);
                        }
                        let dot_claude = root.path.join(".claude").join("CLAUDE.md");
                        if dot_claude.is_file() {
                            provider_files.push(dot_claude);
                        }
                    }
                }
                provider_files.sort();
                for path in provider_files.into_iter().take(MAX_RULES_PER_ROOT) {
                    let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
                    if !seen.insert(canonical.clone()) {
                        continue;
                    }
                    if let Some(doc) = read_rule_doc(
                        &path,
                        leaf,
                        leaf,
                        "workspace",
                        Some(root),
                        &root.path,
                        &specs,
                    ) {
                        rules.push(doc);
                    }
                }

                if leaf == "opencode" {
                    load_opencode_instructions(root, &specs, &mut seen, &mut rules);
                }
            }
        }

        // 兼容旧版按绝对路径生成的规则 ID，并就地迁移为可跨设备匹配的 ID。
        for rule in &rules {
            let legacy = format!("rule:{}:{}", rule.scope, rule.path.to_string_lossy());
            if legacy != rule.id && disabled.contains(&legacy) {
                disabled.insert(rule.id.clone());
                let _ = config.migrate_disabled_rule_id(&legacy, &rule.id);
            }
        }

        Self {
            provider,
            providers,
            rules,
            disabled,
            specs,
        }
    }

    pub fn is_enabled(&self, rule: &RuleDoc) -> bool {
        !self.disabled.contains(&rule.id)
    }

    pub fn enabled_rules(&self) -> impl Iterator<Item = &RuleDoc> {
        self.rules.iter().filter(|rule| self.is_enabled(rule))
    }

    pub fn views(&self) -> Vec<RuleView> {
        self.rules
            .iter()
            .map(|rule| RuleView {
                id: rule.id.clone(),
                name: rule.name.clone(),
                file_name: rule.file_name.clone(),
                source: rule.source.clone(),
                label: rule.label.clone(),
                scope: rule.scope.clone(),
                root_label: rule.root_label.clone(),
                rel_path: rule.rel_path.clone(),
                trigger: rule.trigger.as_str().to_string(),
                globs: rule.globs.clone(),
                description: rule.description.clone(),
                enabled: self.is_enabled(rule),
                raw: rule.raw.clone(),
                truncated: rule.truncated,
                path: rule.path.to_string_lossy().to_string(),
            })
            .collect()
    }

    pub fn manual_briefs(&self) -> Vec<RuleBrief> {
        self.enabled_rules()
            .filter(|rule| rule.trigger == RuleTrigger::Manual)
            .map(|rule| RuleBrief {
                id: rule.id.clone(),
                name: rule.name.clone(),
                description: rule.description.clone(),
            })
            .collect()
    }

    fn rule_tag(rule: &RuleDoc) -> String {
        let mut tag = match &rule.root_label {
            Some(label) => format!("{label}/{}", rule.rel_path),
            None => rule.rel_path.clone(),
        };
        if rule.source != "agents" {
            tag = format!("{} · {}", rule.label, tag);
        }
        tag
    }

    pub fn always_prompt(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        let mut budget = MAX_ALWAYS_CHARS;
        for rule in self
            .enabled_rules()
            .filter(|rule| rule.trigger == RuleTrigger::Always)
        {
            let body = rule.content.trim();
            if body.is_empty() || budget == 0 {
                continue;
            }
            let cap = MAX_RULE_CHARS.min(budget);
            let text = truncate_chars(body, cap);
            let used = text.chars().count();
            budget = budget.saturating_sub(used);
            parts.push(format!("【{}】\n{}", Self::rule_tag(rule), text));
        }
        if parts.is_empty() {
            return None;
        }
        let labels = if self.providers.is_empty() {
            "无".to_string()
        } else {
            self.providers
                .iter()
                .map(|id| provider_label(&self.specs, id))
                .collect::<Vec<_>>()
                .join("/")
        };
        Some(format!(
            "\n\n## 工作区约定与规则（已自动加载，无需再次读取）\n当前规则类型：{labels}\n\n{}",
            parts.join("\n\n")
        ))
    }

    pub fn model_decision_prompt(&self) -> Option<String> {
        let mut lines = Vec::new();
        for rule in self
            .enabled_rules()
            .filter(|rule| rule.trigger == RuleTrigger::ModelDecision)
        {
            if rule.description.trim().is_empty() {
                lines.push(format!("- {}（{}）", rule.name, Self::rule_tag(rule)));
            } else {
                lines.push(format!(
                    "- {}：{}（{}）",
                    rule.name,
                    rule.description.trim(),
                    Self::rule_tag(rule)
                ));
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "\n\n## 可按需读取的规则\n判断与当前任务相关时，先调用 {} 读取完整内容再执行：\n{}",
            RULE_TOOL_READ,
            lines.join("\n")
        ))
    }

    pub fn read(&self, key: &str) -> Result<String, String> {
        let target = key.trim();
        if target.is_empty() {
            return Err("缺少规则名称".to_string());
        }
        let lowered = target.to_ascii_lowercase();
        let found = self
            .rules
            .iter()
            .find(|rule| rule.id == target)
            .or_else(|| {
                self.rules.iter().find(|rule| {
                    rule.name.eq_ignore_ascii_case(target)
                        || rule.file_name.eq_ignore_ascii_case(target)
                        || rule.name.to_ascii_lowercase() == lowered
                })
            })
            .ok_or_else(|| format!("未找到规则：{target}"))?;
        if !self.is_enabled(found) {
            return Err(format!("规则 {} 已被禁用", found.name));
        }
        if found.content.trim().is_empty() {
            return Ok(format!("规则 {} 没有正文内容", found.name));
        }
        Ok(found.content.clone())
    }

    fn matches_touched(&self, rule: &RuleDoc, touched: &str) -> bool {
        if !matches!(rule.trigger, RuleTrigger::Glob) || rule.globs.is_empty() {
            return false;
        }
        let normalized = touched.replace('\\', "/");
        let mut candidates: Vec<String> = Vec::new();
        let cleaned = normalized.trim_start_matches("./").to_string();
        if Path::new(touched).is_absolute() {
            if let Some(root) = &rule.root_path {
                if let Ok(rel) = Path::new(touched).strip_prefix(root) {
                    candidates.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        } else {
            candidates.push(cleaned.clone());
            if let (Some(root), Some(label)) = (&rule.root_path, &rule.root_label) {
                if let Some(rest) = cleaned.strip_prefix(&format!("{label}/")) {
                    candidates.push(rest.to_string());
                }
                let _ = root;
            }
        }
        candidates
            .iter()
            .any(|candidate| rule.globs.iter().any(|glob| glob_matches(glob, candidate)))
    }

    /// Builds the dynamic rules section for glob-matched and `#rule`-mentioned rules.
    pub fn activate_prompt(
        &self,
        touched_paths: &HashSet<String>,
        manual_names: &HashSet<String>,
    ) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        for rule in self.enabled_rules() {
            let matched = match rule.trigger {
                RuleTrigger::Glob => touched_paths
                    .iter()
                    .any(|path| self.matches_touched(rule, path)),
                RuleTrigger::Manual => manual_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&rule.name)),
                _ => false,
            };
            if !matched {
                continue;
            }
            let body = rule.content.trim();
            if body.is_empty() {
                continue;
            }
            parts.push(format!(
                "【{}{}】\n{}",
                Self::rule_tag(rule),
                if rule.trigger == RuleTrigger::Glob {
                    " · 文件匹配"
                } else {
                    " · 手动引入"
                },
                truncate_chars(body, MAX_RULE_CHARS)
            ));
        }
        if parts.is_empty() {
            return None;
        }
        Some(format!(
            "\n\n## 已激活的规则\n{}",
            parts.join("\n\n")
        ))
    }
}

pub fn rule_tool_definition() -> Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": RULE_TOOL_READ,
            "description": "按名称读取项目规则的完整内容（用于「可按需读取的规则」列表中的规则）。",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "规则名称（来自可按需读取的规则列表）"}
                },
                "required": ["name"]
            }
        }
    })
}

// ---------- rule file management ----------

pub fn default_rule_content(provider: &str, trigger: &str) -> String {
    match provider {
        "trae" | "codebuddy" => match trigger {
            "glob" => "---\nglobs:\n  - src/**\n---\n\n".to_string(),
            "model_decision" => "---\ndescription: 描述这条规则适用的场景\n---\n\n".to_string(),
            "manual" => "---\nalwaysApply: false\n---\n\n".to_string(),
            _ => "---\nalwaysApply: true\n---\n\n".to_string(),
        },
        _ => match trigger {
            "glob" => "---\ntrigger: glob\nglob:\n  - src/**\n---\n\n".to_string(),
            "model_decision" => {
                "---\ntrigger: model_decision\ndescription: 描述这条规则适用的场景\n---\n\n".to_string()
            }
            "manual" => "---\ntrigger: manual\n---\n\n".to_string(),
            _ => "---\ntrigger: always_on\n---\n\n".to_string(),
        },
    }
}

pub fn sanitize_rule_file_name(name: &str, provider: &str) -> AppResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::msg("请输入规则名称"));
    }
    let lower = trimmed.to_ascii_lowercase();
    let stem = lower
        .strip_suffix(".md")
        .or_else(|| lower.strip_suffix(".mdc"))
        .unwrap_or(trimmed);
    if stem.is_empty()
        || stem.contains('/')
        || stem.contains('\\')
        || stem.contains("..")
        || stem.starts_with('.')
        || stem
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(AppError::msg("规则名称不能包含路径分隔符或特殊字符"));
    }
    let ext = if provider == "codebuddy" { "mdc" } else { "md" };
    Ok(format!("{stem}.{ext}"))
}

fn provider_rule_dir(root: &Path, specs: &[ProviderInfo], provider: &str) -> PathBuf {
    let rel = provider_dir(specs, provider);
    let target = root.join(&rel);
    if is_rule_file_path(&rel) && !target.is_dir() {
        return target
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.to_path_buf());
    }
    target
}

pub fn create_rule_file(
    roots: &[WorkspaceRoot],
    specs: &[ProviderInfo],
    provider: &str,
    name: &str,
    content: &str,
) -> AppResult<PathBuf> {
    let root = roots
        .first()
        .ok_or_else(|| AppError::msg("当前工作区没有可用文件夹"))?;
    let file_name = sanitize_rule_file_name(name, provider)?;
    let dir = provider_rule_dir(&root.path, specs, provider);
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(&file_name);
    if target.exists() {
        return Err(AppError::msg(format!("已存在同名规则：{file_name}")));
    }
    if content.len() as u64 > MAX_RULE_FILE_BYTES {
        return Err(AppError::msg("规则内容过长"));
    }
    std::fs::write(&target, content)?;
    Ok(target)
}

pub fn create_global_rule_file(dir: &Path, name: &str, content: &str) -> AppResult<PathBuf> {
    let file_name = sanitize_rule_file_name(name, "openwork")?;
    std::fs::create_dir_all(dir)?;
    let target = dir.join(&file_name);
    if target.exists() {
        return Err(AppError::msg(format!("已存在同名规则：{file_name}")));
    }
    if content.len() as u64 > MAX_RULE_FILE_BYTES {
        return Err(AppError::msg("规则内容过长"));
    }
    std::fs::write(&target, content)?;
    Ok(target)
}

pub fn workspace_rule_dir(
    roots: &[WorkspaceRoot],
    specs: &[ProviderInfo],
    provider: &str,
) -> AppResult<PathBuf> {
    let root = roots
        .first()
        .ok_or_else(|| AppError::msg("当前工作区没有可用文件夹"))?;
    let dir = provider_rule_dir(&root.path, specs, provider);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

// ---------- memory (user + project) ----------

pub fn user_memory_path(memory_root: &Path) -> PathBuf {
    memory_root.join("USER.md")
}

pub fn project_memory_path(root: &Path) -> PathBuf {
    root.join(".openwork").join("MEMORY.md")
}

pub fn bot_memory_path(memory_root: &Path, bot_id: &str) -> PathBuf {
    memory_root.join("bots").join(format!("{bot_id}.md"))
}

pub fn memory_summary(content: &str) -> String {
    let text = content.trim();
    if text.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("## ").or_else(|| trimmed.strip_prefix("# ")) {
            if heading.trim() == "摘要" {
                let mut section = Vec::new();
                for next in &lines[index + 1..] {
                    let next_trimmed = next.trim_start();
                    if next_trimmed.starts_with("## ") || next_trimmed.starts_with("# ") {
                        break;
                    }
                    section.push(*next);
                }
                let joined = section.join("\n").trim().to_string();
                if !joined.is_empty() {
                    return truncate_chars(&joined, MEMORY_SUMMARY_CHARS);
                }
            }
        }
    }
    truncate_chars(text, MEMORY_SUMMARY_CHARS)
}

pub struct MemorySnapshot {
    pub user: Option<(String, String, bool)>, // (path display, summary, enabled)
    pub projects: Vec<(String, String, String, bool)>, // (label, path display, summary, enabled)
}

impl MemorySnapshot {
    pub fn load(memory_root: &Path, roots: &[WorkspaceRoot], config: &ConfigStore) -> Self {
        let (user_enabled, project_enabled) = config.memory_enabled().unwrap_or((true, true));
        let user_path = user_memory_path(memory_root);
        let user = std::fs::read_to_string(&user_path)
            .ok()
            .map(|content| memory_summary(&content))
            .filter(|summary| !summary.is_empty())
            .map(|summary| (user_path.to_string_lossy().to_string(), summary, user_enabled));
        let mut projects = Vec::new();
        for root in roots {
            let path = project_memory_path(&root.path);
            if let Ok(content) = std::fs::read_to_string(&path) {
                let summary = memory_summary(&content);
                if !summary.is_empty() {
                    projects.push((
                        root.label.clone(),
                        path.to_string_lossy().to_string(),
                        summary,
                        project_enabled,
                    ));
                }
            }
        }
        Self { user, projects }
    }

    pub fn prompt_section(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some((_, summary, true)) = &self.user {
            parts.push(format!("### 用户记忆\n{}", summary.trim()));
        }
        for (label, _, summary, enabled) in &self.projects {
            if *enabled && !summary.trim().is_empty() {
                parts.push(format!("### 项目记忆（{}）\n{}", label, summary.trim()));
            }
        }
        if parts.is_empty() {
            return None;
        }
        Some(format!(
            "\n\n## 记忆\n以下为长期记忆摘要，需要完整内容时调用 {} 工具读取（action=read）：\n{}",
            MEMORY_TOOL,
            parts.join("\n\n")
        ))
    }
}

fn read_text_or_empty(path: &Path) -> AppResult<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

fn write_memory_with_limit(path: &Path, content: &str) -> AppResult<()> {
    if content.len() > MAX_MEMORY_BYTES {
        return Err(AppError::msg(format!(
            "记忆内容超过 {}KB 上限，请先精简或删除部分内容",
            MAX_MEMORY_BYTES / 1024
        )));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content)?;
    Ok(())
}

pub fn write_memory_file(path: &Path, content: &str) -> AppResult<()> {
    write_memory_with_limit(path, content)
}

pub fn append_memory(path: &Path, content: &str) -> AppResult<()> {
    let item = content.trim();
    if item.is_empty() {
        return Err(AppError::msg("记忆内容不能为空"));
    }
    let existing = read_text_or_empty(path)?;
    let mut next = existing;
    if next.trim().is_empty() {
        next = "# 记忆\n\n".to_string();
    }
    if !next.ends_with('\n') {
        next.push('\n');
    }
    let date = chrono::Local::now().format("%Y-%m-%d");
    next.push_str(&format!("- {date} {item}\n"));
    write_memory_with_limit(path, &next)
}

fn is_memory_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("# ") || trimmed.starts_with("## ")
}

pub fn replace_memory_section(path: &Path, section: &str, content: &str) -> AppResult<()> {
    let section = section.trim().trim_start_matches('#').trim();
    if section.is_empty() {
        return Err(AppError::msg("缺少小节标题"));
    }
    let existing = read_text_or_empty(path);
    let existing = existing?;
    let lines: Vec<&str> = existing.lines().collect();
    let heading = format!("## {section}");
    let start = lines.iter().position(|line| {
        let trimmed = line.trim();
        trimmed == heading || trimmed == format!("# {section}")
    });
    let new_heading = format!("## {section}");
    let replacement_body = content.trim();
    let mut out: Vec<String> = Vec::new();
    match start {
        Some(start_index) => {
            out.extend(lines[..start_index].iter().map(|line| line.to_string()));
            out.push(new_heading);
            if !replacement_body.is_empty() {
                out.push(String::new());
                out.push(replacement_body.to_string());
            }
            let mut end_index = lines.len();
            for (index, line) in lines.iter().enumerate().skip(start_index + 1) {
                if is_memory_heading(line) {
                    end_index = index;
                    break;
                }
            }
            if end_index < lines.len() {
                out.push(String::new());
                out.extend(lines[end_index..].iter().map(|line| line.to_string()));
            }
        }
        None => {
            if !existing.trim().is_empty() {
                out.push(existing.trim_end().to_string());
                out.push(String::new());
            } else {
                out.push("# 记忆".to_string());
                out.push(String::new());
            }
            out.push(new_heading);
            if !replacement_body.is_empty() {
                out.push(String::new());
                out.push(replacement_body.to_string());
            }
        }
    }
    let mut text = out.join("\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    write_memory_with_limit(path, &text)
}

pub fn memory_tool_definition() -> Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": MEMORY_TOOL,
            "description": "读写长期记忆（跨会话保留）。scope=user 为用户全局偏好，scope=project 为当前项目记忆（多文件夹时可用 root 指定文件夹标签），scope=bot 为当前机器人的工作记忆（仅机器人会话可用）。action=read 读取完整内容；append 追加一条带日期的要点（适合用户说“记住…”时）；replace 替换指定 section 小节内容（用于整理归纳）。单份记忆上限 8KB。",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["read", "append", "replace"], "description": "操作类型"},
                    "scope": {"type": "string", "enum": ["user", "project", "bot"], "description": "作用域，默认 user"},
                    "root": {"type": "string", "description": "可选，多文件夹工作区时指定项目记忆所属的文件夹标签"},
                    "section": {"type": "string", "description": "replace 时的目标小节标题"},
                    "content": {"type": "string", "description": "append/replace 时的记忆内容"}
                },
                "required": ["action"]
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::new_id;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openwork-rules-{prefix}-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn temp_config(prefix: &str) -> (ConfigStore, PathBuf) {
        let dir = temp_dir(prefix);
        (ConfigStore::open(&dir).unwrap(), dir)
    }

    fn root_for(path: &Path) -> Vec<WorkspaceRoot> {
        vec![WorkspaceRoot {
            label: path.file_name().unwrap().to_string_lossy().to_string(),
            path: path.to_path_buf(),
        }]
    }

    #[test]
    fn frontmatter_parses_qoder_and_trae_fields() {
        let raw = "---\ntrigger: model_decision\ndescription: 修改 API 时使用\nglob:\n  - src/api/**\n  - \"**/*.test.ts\"\n---\n\n# API 规则\n使用共享 schema";
        let (fm, body) = parse_frontmatter(raw);
        let (trigger, globs, description) = resolve_rule_meta("qoder", &fm);
        assert_eq!(trigger, RuleTrigger::ModelDecision);
        assert_eq!(globs, vec!["src/api/**", "**/*.test.ts"]);
        assert_eq!(description, "修改 API 时使用");
        assert!(body.contains("使用共享 schema"));

        let trae = "---\nalwaysApply: true\n---\n始终规则";
        let (fm, _) = parse_frontmatter(trae);
        assert_eq!(resolve_rule_meta("trae", &fm).0, RuleTrigger::Always);

        let trae_globs = "---\nglobs: \"src/**/*.py\"\n---\n文件规则";
        let (fm, _) = parse_frontmatter(trae_globs);
        let (trigger, globs, _) = resolve_rule_meta("trae", &fm);
        assert_eq!(trigger, RuleTrigger::Glob);
        assert_eq!(globs, vec!["src/**/*.py"]);

        let trae_desc = "---\ndescription: 写测试时用\n---\n智能规则";
        let (fm, _) = parse_frontmatter(trae_desc);
        assert_eq!(resolve_rule_meta("trae", &fm).0, RuleTrigger::ModelDecision);

        let trae_manual = "---\nalwaysApply: false\n---\n手动规则";
        let (fm, _) = parse_frontmatter(trae_manual);
        assert_eq!(resolve_rule_meta("trae", &fm).0, RuleTrigger::Manual);

        let qoder_compat = "---\nalwaysApply: true\n---\n兼容";
        let (fm, _) = parse_frontmatter(qoder_compat);
        assert_eq!(resolve_rule_meta("qoder", &fm).0, RuleTrigger::Always);

        let qoder_paths = "---\npaths:\n  - src/**/*.ts\n---\n路径";
        let (fm, _) = parse_frontmatter(qoder_paths);
        let (trigger, globs, _) = resolve_rule_meta("qoder", &fm);
        assert_eq!(trigger, RuleTrigger::Glob);
        assert_eq!(globs, vec!["src/**/*.ts"]);

        let plain = "# 普通规则";
        let (fm, body) = parse_frontmatter(plain);
        assert_eq!(resolve_rule_meta("qoder", &fm).0, RuleTrigger::Always);
        assert_eq!(body, "# 普通规则");
    }

    #[test]
    fn glob_matches_gitignore_style_patterns() {
        assert!(glob_matches("*.md", "docs/guide.md"));
        assert!(glob_matches("src/**/*.ts", "src/a/b/c.ts"));
        assert!(glob_matches("src/**/*.ts", "src/a.ts"));
        assert!(glob_matches("*.{ts,tsx}", "src/app.tsx"));
        assert!(glob_matches("**/*.test.ts", "app.test.ts"));
        assert!(glob_matches("/README.md", "README.md"));
        assert!(!glob_matches("/README.md", "docs/README.md"));
        assert!(glob_matches("module/**", "module/a/b.js"));
        assert!(!glob_matches("src/**/*.ts", "test/app.ts"));
    }

    #[test]
    fn each_provider_only_loads_its_dialect() {
        let ws = temp_dir("dialects");
        std::fs::write(ws.join("AGENTS.md"), "# 通用约定\n基线规则").unwrap();
        std::fs::create_dir_all(ws.join(".trae/rules")).unwrap();
        std::fs::write(
            ws.join(".trae/rules/project_rules.md"),
            "---\nalwaysApply: true\n---\nTRAE 规则正文",
        )
        .unwrap();
        std::fs::create_dir_all(ws.join(".qoder/rules")).unwrap();
        std::fs::write(
            ws.join(".qoder/rules/project_rules.md"),
            "---\ntrigger: always_on\n---\nQODER 规则正文",
        )
        .unwrap();
        std::fs::create_dir_all(ws.join(".opencode/rules")).unwrap();
        std::fs::write(
            ws.join(".opencode/rules/project_rules.md"),
            "OPENCODE 规则正文",
        )
        .unwrap();
        std::fs::create_dir_all(ws.join(".codebuddy/rules/project-rules")).unwrap();
        std::fs::write(
            ws.join(".codebuddy/rules/project-rules/RULE.mdc"),
            "---\nalwaysApply: true\n---\nCODEBUDDY 规则正文",
        )
        .unwrap();
        let (config, config_dir) = temp_config("dialects-config");
        let roots = root_for(&ws);
        let user_rules = config_dir.join("rules");
        std::fs::create_dir_all(&user_rules).unwrap();
        std::fs::write(
            user_rules.join("global.md"),
            "---\ntrigger: always_on\n---\n全局规则正文",
        )
        .unwrap();

        assert_eq!(
            detect_providers(&roots, &provider_infos_with(&[])),
            vec!["trae", "qoder", "opencode", "codebuddy"]
        );

        let trae = RuleRegistry::load(&roots, &user_rules, &["trae".to_string()], true, &config);
        assert!(trae.rules.iter().any(|r| r.content.contains("TRAE 规则正文")));
        assert!(trae.rules.iter().any(|r| r.content.contains("基线规则")));
        assert!(trae.rules.iter().any(|r| r.content.contains("全局规则正文")));
        assert!(!trae.rules.iter().any(|r| r.content.contains("QODER 规则正文")));
        assert!(!trae.rules.iter().any(|r| r.content.contains("OPENCODE 规则正文")));
        let trae_prompt = trae.always_prompt().unwrap();
        assert!(
            trae_prompt.find("全局规则正文").unwrap() < trae_prompt.find("TRAE 规则正文").unwrap()
        );

        let qoder = RuleRegistry::load(&roots, &user_rules, &["qoder".to_string()], true, &config);
        assert!(qoder.rules.iter().any(|r| r.content.contains("QODER 规则正文")));
        assert!(!qoder.rules.iter().any(|r| r.content.contains("TRAE 规则正文")));

        let opencode = RuleRegistry::load(
            &roots,
            &user_rules,
            &["opencode".to_string()],
            true,
            &config,
        );
        assert!(opencode
            .rules
            .iter()
            .any(|r| r.content.contains("OPENCODE 规则正文")));
        assert!(!opencode.rules.iter().any(|r| r.content.contains("QODER 规则正文")));

        let codebuddy = RuleRegistry::load(
            &roots,
            &user_rules,
            &["codebuddy".to_string()],
            true,
            &config,
        );
        assert!(codebuddy
            .rules
            .iter()
            .any(|r| r.content.contains("CODEBUDDY 规则正文")));

        let combined = RuleRegistry::load(
            &roots,
            &user_rules,
            &["trae".to_string(), "qoder".to_string()],
            true,
            &config,
        );
        assert!(combined.rules.iter().any(|r| r.content.contains("TRAE 规则正文")));
        assert!(combined.rules.iter().any(|r| r.content.contains("QODER 规则正文")));
        assert!(!combined.rules.iter().any(|r| r.content.contains("OPENCODE 规则正文")));
        assert!(combined.always_prompt().unwrap().contains("当前规则类型：Trae/Qoder"));

        let no_agents = RuleRegistry::load(
            &roots,
            &user_rules,
            &["trae".to_string()],
            false,
            &config,
        );
        assert!(!no_agents.rules.iter().any(|r| r.content.contains("基线规则")));
        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&config_dir);
    }

    #[test]
    fn opencode_instructions_load_local_files_and_skip_urls() {
        let ws = temp_dir("opencode-config");
        std::fs::create_dir_all(ws.join("docs/guidelines")).unwrap();
        std::fs::write(ws.join("docs/guidelines/style.md"), "STYLE 正文").unwrap();
        std::fs::write(ws.join("extra.md"), "EXTRA 正文").unwrap();
        std::fs::write(
            ws.join("opencode.jsonc"),
            "{\n  // 注释\n  \"instructions\": [\n    \"docs/guidelines/*.md\",\n    \"extra.md\",\n    \"https://example.com/rules.md\",\n  ],\n}\n",
        )
        .unwrap();
        let (config, config_dir) = temp_config("opencode-config-cfg");
        let roots = root_for(&ws);
        let registry = RuleRegistry::load(
            &roots,
            &config_dir.join("rules"),
            &["opencode".to_string()],
            true,
            &config,
        );
        assert!(registry.rules.iter().any(|r| r.content.contains("STYLE 正文")));
        assert!(registry.rules.iter().any(|r| r.content.contains("EXTRA 正文")));
        assert_eq!(registry.rules.len(), 2);
        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&config_dir);
    }

    #[test]
    fn registry_prompts_activation_and_disabling() {
        let ws = temp_dir("activation");
        std::fs::create_dir_all(ws.join(".openwork/rules")).unwrap();
        std::fs::write(
            ws.join(".openwork/rules/always.md"),
            "---\ntrigger: always_on\n---\n始终规则正文",
        )
        .unwrap();
        std::fs::write(
            ws.join(".openwork/rules/glob.md"),
            "---\ntrigger: glob\nglob:\n  - src/**/*.ts\n---\n匹配规则正文",
        )
        .unwrap();
        std::fs::write(
            ws.join(".openwork/rules/decision.md"),
            "---\ntrigger: model_decision\ndescription: 修改 API 时\nalwaysApply: false\n---\n决策规则正文",
        )
        .unwrap();
        std::fs::write(
            ws.join(".openwork/rules/manual.md"),
            "---\ntrigger: manual\n---\n手动规则正文",
        )
        .unwrap();
        let (config, config_dir) = temp_config("activation-cfg");
        let roots = root_for(&ws);
        let registry = RuleRegistry::load(
            &roots,
            &config_dir.join("rules"),
            &["openwork".to_string()],
            true,
            &config,
        );

        let always = registry.always_prompt().unwrap();
        assert!(always.contains("始终规则正文"));
        assert!(!always.contains("匹配规则正文"));
        let decision = registry.model_decision_prompt().unwrap();
        assert!(decision.contains("decision"));
        assert!(decision.contains("修改 API 时"));
        assert!(decision.contains("rule_read"));

        let mut touched = HashSet::new();
        let mut manual = HashSet::new();
        assert!(registry.activate_prompt(&touched, &manual).is_none());
        touched.insert("src/app/main.ts".to_string());
        let activated = registry.activate_prompt(&touched, &manual).unwrap();
        assert!(activated.contains("匹配规则正文"));
        assert!(!activated.contains("手动规则正文"));
        manual.insert("manual".to_string());
        let activated = registry.activate_prompt(&touched, &manual).unwrap();
        assert!(activated.contains("手动规则正文"));
        assert!(registry.read("decision").unwrap().contains("决策规则正文"));
        assert_eq!(registry.manual_briefs().len(), 1);

        let glob_id = registry
            .rules
            .iter()
            .find(|rule| rule.name == "glob")
            .unwrap()
            .id
            .clone();
        config.set_rule_enabled(&glob_id, false).unwrap();
        let registry = RuleRegistry::load(
            &roots,
            &config_dir.join("rules"),
            &["openwork".to_string()],
            true,
            &config,
        );
        let after_disable = registry.activate_prompt(&touched, &manual).unwrap();
        assert!(after_disable.contains("手动规则正文"));
        assert!(!after_disable.contains("匹配规则正文"));
        assert!(registry.read("glob").unwrap_err().contains("禁用"));
        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&config_dir);
    }

    #[test]
    fn create_rule_file_validates_and_writes_native_format() {
        let ws = temp_dir("create-rule");
        let roots = root_for(&ws);
        let specs = provider_infos_with(&[]);
        let target = create_rule_file(&roots, &specs, "codebuddy", "style", "---\nalwaysApply: true\n---\n正文").unwrap();
        assert!(target.ends_with("project-rules/style.mdc"));
        assert!(target.is_file());
        let duplicate = create_rule_file(&roots, &specs, "codebuddy", "style", "x").unwrap_err();
        assert!(duplicate.to_string().contains("同名"));
        let bad = create_rule_file(&roots, &specs, "trae", "../evil", "x").unwrap_err();
        assert!(bad.to_string().contains("特殊字符"));
        let trae = create_rule_file(&roots, &specs, "trae", "project_rules", "---\nalwaysApply: true\n---\n正文").unwrap();
        assert!(trae.ends_with(".trae/rules/project_rules.md"));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn custom_rule_provider_loads_from_custom_path() {
        let ws = temp_dir("custom-provider");
        std::fs::create_dir_all(ws.join("docs/ai-rules")).unwrap();
        std::fs::write(
            ws.join("docs/ai-rules/style.md"),
            "---\ntrigger: always_on\n---\n自定义规则正文",
        )
        .unwrap();
        let (config, config_dir) = temp_config("custom-provider-cfg");
        assert!(normalize_custom_provider_path("../evil").is_err());
        assert!(normalize_custom_provider_path("C:\\rules").is_err());
        assert_eq!(
            normalize_custom_provider_path("./docs/ai-rules/").unwrap(),
            "docs/ai-rules"
        );
        let provider = config
            .save_custom_rule_provider("My Rules", "docs/ai-rules")
            .unwrap();
        assert!(config.save_custom_rule_provider("My Rules", "docs/other").is_err());
        let specs = provider_infos(&config);
        let roots = root_for(&ws);
        assert_eq!(detect_providers(&roots, &specs), vec![provider.id.clone()]);
        let registry = RuleRegistry::load(
            &roots,
            &config_dir.join("rules"),
            &[provider.id.clone()],
            false,
            &config,
        );
        assert!(registry.rules.iter().any(|rule| rule.content.contains("自定义规则正文")));
        assert!(registry.always_prompt().unwrap().contains("当前规则类型：My Rules"));
        let target = create_rule_file(
            &roots,
            &specs,
            &provider.id,
            "extra",
            "---\ntrigger: always_on\n---\n新增",
        )
        .unwrap();
        assert!(target.ends_with("docs/ai-rules/extra.md"));
        config.delete_custom_rule_provider(&provider.id).unwrap();
        assert!(config.custom_rule_providers().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&config_dir);
    }

    #[test]
    fn memory_append_replace_and_summary_limits() {
        let dir = temp_dir("memory");
        let path = dir.join(".openwork").join("MEMORY.md");
        append_memory(&path, "项目使用 Rust 2024").unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("项目使用 Rust 2024"));
        append_memory(&path, "提交前运行 cargo test").unwrap();
        write_memory_file(&path, "# 记忆\n\n## 摘要\n简短摘要\n\n## 事实\n旧内容\n").unwrap();
        assert_eq!(memory_summary(&std::fs::read_to_string(&path).unwrap()), "简短摘要");
        replace_memory_section(&path, "事实", "新内容").unwrap();
        let updated = std::fs::read_to_string(&path).unwrap();
        assert!(updated.contains("## 事实\n\n新内容"));
        assert!(!updated.contains("旧内容"));
        assert!(updated.contains("## 摘要"));
        replace_memory_section(&path, "新增", "新增小节").unwrap();
        let updated = std::fs::read_to_string(&path).unwrap();
        assert!(updated.contains("## 新增\n\n新增小节"));

        let huge = "x".repeat(MAX_MEMORY_BYTES + 10);
        let error = write_memory_file(&path, &huge).unwrap_err();
        assert!(error.to_string().contains("上限"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
