use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::ApprovalMode;
use crate::config::ConfigStore;
use crate::db::Db;
use crate::error::{AppError, AppResult};

pub const PERMISSIONS_FILE: &str = "permissions.json";
const CONFIG_VERSION: u32 = 1;

const COMMAND_TOOLS: &[&str] = &["terminal_run", "process_start"];

const READ_ONLY_TOOLS: &[&str] = &[
    "file_list",
    "file_read",
    "grep",
    "glob",
    "web_search",
    "web_fetch",
    "skill_read",
    "skill_list_files",
    "explore",
    "task",
    "task_status",
    "todo_write",
    "env_probe",
    "process_list",
    "process_output",
    "process_input",
    "process_signal",
    "process_stop",
    "screen_capture",
    "window_list",
    "session_search",
    "session_read",
    "render_preview",
];

const FILE_WRITE_TOOLS: &[&str] = &[
    "file_write",
    "edit",
    "file_move",
    "file_copy",
    "file_mkdir",
];

fn default_version() -> u32 {
    CONFIG_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommandRule {
    pub pattern: String,
    pub decision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PathRule {
    pub scope: String,
    pub decision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub tools: BTreeMap<String, String>,
    #[serde(default)]
    pub command_rules: Vec<CommandRule>,
    #[serde(default)]
    pub path_rules: Vec<PathRule>,
}

fn default_mode() -> String {
    "auto".to_string()
}

impl Default for PermissionConfig {
    fn default() -> Self {
        let mut tools = BTreeMap::new();
        tools.insert("file_delete".to_string(), "ask".to_string());
        Self {
            version: CONFIG_VERSION,
            mode: default_mode(),
            tools,
            command_rules: vec![
                CommandRule {
                    pattern: r"(?i)(^|[;&|]\s*)rm\s+-[a-z]*r[a-z]*f[a-z]*\s+/(\s|\*|$)".to_string(),
                    decision: "deny".to_string(),
                },
                CommandRule {
                    pattern: r"(?i)(^|[;&|]\s*)(format|diskpart|mkfs(\.\w+)?|fdisk)\b".to_string(),
                    decision: "deny".to_string(),
                },
                CommandRule {
                    pattern: r"(?i)(^|[;&|]\s*)(shutdown|reboot|poweroff|halt)\b".to_string(),
                    decision: "deny".to_string(),
                },
                CommandRule {
                    pattern: r"(?i)(^|[;&|]\s*)del\s+/[sqf]+\s+[a-z]:\\".to_string(),
                    decision: "deny".to_string(),
                },
                CommandRule {
                    pattern: r">\s*/dev/(sd|disk|nvme)".to_string(),
                    decision: "deny".to_string(),
                },
            ],
            path_rules: vec![
                PathRule {
                    scope: "workspace".to_string(),
                    decision: "allow".to_string(),
                },
                PathRule {
                    scope: "outside".to_string(),
                    decision: "deny".to_string(),
                },
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow { rule_source: String },
    Ask { reason: String, rule_source: String },
    Deny { reason: String, rule_source: String },
}

#[derive(Default)]
struct SessionRules {
    tools: HashSet<String>,
    commands: Vec<String>,
}

#[derive(Clone)]
pub struct PermissionStore {
    dir: PathBuf,
    lock: Arc<Mutex<()>>,
    session: Arc<Mutex<SessionRules>>,
}

impl PermissionStore {
    pub fn open(dir: &Path) -> AppResult<Self> {
        std::fs::create_dir_all(dir)?;
        let store = Self {
            dir: dir.to_path_buf(),
            lock: Arc::new(Mutex::new(())),
            session: Arc::new(Mutex::new(SessionRules::default())),
        };
        if !store.path().exists() {
            let _ = store.write(&PermissionConfig::default());
        }
        Ok(store)
    }

    fn path(&self) -> PathBuf {
        self.dir.join(PERMISSIONS_FILE)
    }

    fn with_lock<T>(&self, f: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        f()
    }

    pub fn load(&self) -> PermissionConfig {
        let path = self.path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return PermissionConfig::default();
        };
        if raw.trim().is_empty() {
            return PermissionConfig::default();
        }
        serde_json::from_str(&raw).unwrap_or_else(|error| {
            eprintln!("[openwork] permissions.json 解析失败，使用默认规则：{error}");
            PermissionConfig::default()
        })
    }

    fn write(&self, config: &PermissionConfig) -> AppResult<()> {
        let path = self.path();
        let mut text = serde_json::to_string_pretty(config)?;
        text.push('\n');
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        if let Err(error) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(error.into());
        }
        Ok(())
    }

    pub fn save(&self, config: &PermissionConfig) -> AppResult<()> {
        self.with_lock(|| self.write(config))
    }

    pub fn set_mode(&self, mode: &str) -> AppResult<()> {
        self.with_lock(|| {
            let mut config = self.load();
            config.mode = mode.to_string();
            self.write(&config)
        })
    }

    fn session_matches_tool(&self, tool: &str) -> bool {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tools
            .contains(tool)
    }

    fn session_matches_command(&self, command: &str) -> bool {
        let guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
        guard.commands.iter().any(|pattern| {
            Regex::new(pattern)
                .map(|regex| regex.is_match(command))
                .unwrap_or(false)
        })
    }

    /// Records a user approval for future calls. `scope` is `session` or `always`.
    /// Returns the rule source label recorded in audit logs.
    pub fn remember(
        &self,
        tool: &str,
        command: Option<&str>,
        scope: &str,
    ) -> AppResult<String> {
        let trimmed_command = command.map(str::trim).filter(|value| !value.is_empty());
        if COMMAND_TOOLS.contains(&tool) && trimmed_command.is_some() {
            let pattern = format!("^{}$", regex::escape(trimmed_command.unwrap()));
            if scope == "always" {
                self.with_lock(|| {
                    let mut config = self.load();
                    if !config
                        .command_rules
                        .iter()
                        .any(|rule| rule.pattern == pattern && rule.decision == "allow")
                    {
                        config.command_rules.push(CommandRule {
                            pattern: pattern.clone(),
                            decision: "allow".to_string(),
                        });
                        self.write(&config)?;
                    }
                    Ok(())
                })?;
                return Ok("user:always_rule".to_string());
            }
            let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.commands.contains(&pattern) {
                guard.commands.push(pattern);
            }
            return Ok("user:session_rule".to_string());
        }
        if scope == "always" {
            self.with_lock(|| {
                let mut config = self.load();
                config
                    .tools
                    .insert(tool.to_string(), "allow".to_string());
                self.write(&config)
            })?;
            return Ok("user:always_rule".to_string());
        }
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tools
            .insert(tool.to_string());
        Ok("user:session_rule".to_string())
    }

    pub fn decide(&self, tool: &str, args: &Value, mode: ApprovalMode) -> Decision {
        let config = self.load();
        let command = extract_command(args);

        // 1. Hard deny rules cannot be bypassed by full-access mode.
        if let Some(command) = command {
            for rule in &config.command_rules {
                if !rule.decision.eq_ignore_ascii_case("deny") {
                    continue;
                }
                if regex_matches(&rule.pattern, command) {
                    return Decision::Deny {
                        reason: format!("命中禁止执行的命令规则：{}", rule.pattern),
                        rule_source: "config:command_rule(deny)".to_string(),
                    };
                }
            }
        }

        // 2. Full mode allows everything else.
        if mode == ApprovalMode::Full {
            return Decision::Allow {
                rule_source: "mode:full".to_string(),
            };
        }

        // 3. Session rules granted by the user in this app session override config rules.
        if let Some(command) = command {
            if self.session_matches_command(command) {
                return Decision::Allow {
                    rule_source: "user:session_rule".to_string(),
                };
            }
        }
        if self.session_matches_tool(tool) {
            return Decision::Allow {
                rule_source: "user:session_rule".to_string(),
            };
        }

        // 4. Tool-level rules from permissions.json.
        if let Some(decision) = lookup_tool_rule(&config.tools, tool) {
            return decision_from_rule(decision, "config:tool_rule", &format!("工具 {tool} 的规则"));
        }

        // 5. Command allow/deny rules.
        if let Some(command) = command {
            for rule in &config.command_rules {
                if rule.decision.eq_ignore_ascii_case("deny") {
                    continue;
                }
                if regex_matches(&rule.pattern, command) {
                    return decision_from_rule(
                        &rule.decision,
                        "config:command_rule",
                        &format!("命令匹配规则 {}", rule.pattern),
                    );
                }
            }
        }

        // 6. Mode defaults.
        if READ_ONLY_TOOLS.contains(&tool) || FILE_WRITE_TOOLS.contains(&tool) {
            return Decision::Allow {
                rule_source: "default:builtin".to_string(),
            };
        }
        match tool {
            tool if crate::browser::is_tool(tool) => match mode {
                ApprovalMode::Ask => Decision::Ask {
                    reason: "当前审批模式为每次询问".to_string(),
                    rule_source: "mode:ask".to_string(),
                },
                ApprovalMode::Auto => {
                    if crate::browser::is_read_tool(tool) {
                        Decision::Allow {
                            rule_source: "auto:browser_read".to_string(),
                        }
                    } else {
                        Decision::Ask {
                            reason: "浏览器交互操作默认需要确认（可在权限设置中改为 allow）".to_string(),
                            rule_source: "auto:browser".to_string(),
                        }
                    }
                }
                ApprovalMode::Full => Decision::Allow {
                    rule_source: "mode:full".to_string(),
                },
            },
            tool if crate::computer::is_input_tool(tool) => match mode {
                ApprovalMode::Ask => Decision::Ask {
                    reason: "当前审批模式为每次询问".to_string(),
                    rule_source: "mode:ask".to_string(),
                },
                ApprovalMode::Auto => Decision::Allow {
                    rule_source: "auto:computer_control".to_string(),
                },
                ApprovalMode::Full => Decision::Allow {
                    rule_source: "mode:full".to_string(),
                },
            },
            "terminal_run" | "process_start" => {
                let command = command.unwrap_or("");
                match mode {
                    ApprovalMode::Ask => Decision::Ask {
                        reason: "当前审批模式为每次询问".to_string(),
                        rule_source: "mode:ask".to_string(),
                    },
                    ApprovalMode::Auto => {
                        if crate::agent::is_risky_command(command) {
                            Decision::Ask {
                                reason: "命令包含潜在风险（删除、越界路径、网络访问、提权等）"
                                    .to_string(),
                                rule_source: "auto:is_risky_command".to_string(),
                            }
                        } else {
                            Decision::Allow {
                                rule_source: "auto:safe".to_string(),
                            }
                        }
                    }
                    ApprovalMode::Full => Decision::Allow {
                        rule_source: "mode:full".to_string(),
                    },
                }
            }
            _ => Decision::Ask {
                reason: format!("工具 {tool} 未配置权限规则"),
                rule_source: "default:unknown_tool".to_string(),
            },
        }
    }

    /// Decision for external MCP tools: falls back to the server approval policy.
    pub fn decide_external(
        &self,
        exposed_name: &str,
        server_policy: &str,
        args: &Value,
        mode: ApprovalMode,
    ) -> Decision {
        let config = self.load();
        if mode == ApprovalMode::Full {
            return Decision::Allow {
                rule_source: "mode:full".to_string(),
            };
        }
        if self.session_matches_tool(exposed_name) {
            return Decision::Allow {
                rule_source: "user:session_rule".to_string(),
            };
        }
        if let Some(decision) = lookup_tool_rule(&config.tools, exposed_name) {
            return decision_from_rule(
                decision,
                "config:tool_rule",
                &format!("工具 {exposed_name} 的规则"),
            );
        }
        let _ = args;
        if server_policy == crate::models::MCP_APPROVAL_AUTO {
            Decision::Allow {
                rule_source: "mcp:approval_policy(auto)".to_string(),
            }
        } else {
            Decision::Ask {
                reason: "外部 MCP 服务配置为每次调用前询问".to_string(),
                rule_source: "mcp:approval_policy(ask)".to_string(),
            }
        }
    }
}

fn extract_command(args: &Value) -> Option<&str> {
    args.get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn regex_matches(pattern: &str, text: &str) -> bool {
    Regex::new(pattern)
        .map(|regex| regex.is_match(text))
        .unwrap_or(false)
}

fn lookup_tool_rule<'a>(rules: &'a BTreeMap<String, String>, tool: &str) -> Option<&'a str> {
    if let Some(decision) = rules.get(tool) {
        return Some(decision.as_str());
    }
    for (key, decision) in rules {
        if let Some(prefix) = key.strip_suffix('*')
            && tool.starts_with(prefix)
        {
            return Some(decision.as_str());
        }
    }
    None
}

fn decision_from_rule(rule: &str, source: &str, label: &str) -> Decision {
    match rule.trim().to_ascii_lowercase().as_str() {
        "allow" => Decision::Allow {
            rule_source: source.to_string(),
        },
        "deny" => Decision::Deny {
            reason: format!("{label}为禁止执行（deny）"),
            rule_source: source.to_string(),
        },
        _ => Decision::Ask {
            reason: format!("{label}要求确认"),
            rule_source: source.to_string(),
        },
    }
}

// ---------- runtime isolation & redaction ----------

pub fn is_sensitive_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.contains("API_KEY")
        || upper.contains("APIKEY")
        || upper.contains("_TOKEN")
        || upper.ends_with("TOKEN")
        || upper.contains("SECRET")
        || upper.contains("PASSWORD")
        || upper.contains("PASSWD")
        || upper.contains("CREDENTIAL")
        || upper.contains("PRIVATE_KEY")
}

pub fn sanitized_env_vars() -> Vec<(String, String)> {
    std::env::vars()
        .filter(|(key, _)| !is_sensitive_env_name(key))
        .collect()
}

pub fn collect_secrets(db: &Db, config: &ConfigStore) -> Vec<String> {
    let mut secrets: Vec<String> = Vec::new();
    if let Ok(providers) = config.list_model_providers() {
        for provider in providers {
            secrets.push(provider.api_key);
        }
    }
    for key in ["provider_api_key", crate::models::KEY_WEB_SEARCH_API_KEY] {
        if let Ok(Some(value)) = db.get_setting(key) {
            secrets.push(crate::secrets::open_or_original(&value));
        }
    }
    for spec in crate::websearch::PROVIDERS {
        secrets.push(crate::websearch::api_key_for(db, spec));
    }
    secrets.retain(|value| value.trim().len() >= 6);
    secrets.sort();
    secrets.dedup();
    secrets
}

pub fn redact_secrets(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        let trimmed = secret.trim();
        if trimmed.len() >= 6 && out.contains(trimmed) {
            out = out.replace(trimmed, "***");
        }
    }
    out
}

pub fn permission_summary(decision: &Decision) -> (bool, Option<String>, Option<String>) {
    match decision {
        Decision::Allow { rule_source } => (true, None, Some(rule_source.clone())),
        Decision::Ask {
            reason,
            rule_source,
        } => (false, Some(reason.clone()), Some(rule_source.clone())),
        Decision::Deny {
            reason,
            rule_source,
        } => (false, Some(reason.clone()), Some(rule_source.clone())),
    }
}

#[allow(dead_code)]
pub fn ensure_dir(path: &Path) -> AppResult<()> {
    std::fs::create_dir_all(path).map_err(|error| AppError::msg(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_store() -> (PermissionStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("openwork-perm-{}", uuid::Uuid::new_v4()));
        let store = PermissionStore::open(&dir).unwrap();
        (store, dir)
    }

    #[test]
    fn defaults_write_and_decide_by_mode() {
        let (store, dir) = temp_store();
        assert!(dir.join(PERMISSIONS_FILE).exists());
        let cmd = json!({"command": "git status"});
        assert!(matches!(
            store.decide("terminal_run", &cmd, ApprovalMode::Ask),
            Decision::Ask { .. }
        ));
        assert!(matches!(
            store.decide("terminal_run", &cmd, ApprovalMode::Auto),
            Decision::Allow { .. }
        ));
        assert!(matches!(
            store.decide("file_write", &json!({"path": "a.md"}), ApprovalMode::Ask),
            Decision::Allow { .. }
        ));
        assert!(matches!(
            store.decide("file_delete", &json!({"path": "a.md"}), ApprovalMode::Auto),
            Decision::Ask { .. }
        ));
        // Hard deny cannot be bypassed by full mode.
        let denied = store.decide(
            "terminal_run",
            &json!({"command": "rm -rf / --no-preserve-root"}),
            ApprovalMode::Full,
        );
        assert!(matches!(denied, Decision::Deny { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn computer_control_tools_follow_approval_mode() {
        let (store, dir) = temp_store();
        assert!(matches!(
            store.decide("screen_capture", &json!({}), ApprovalMode::Ask),
            Decision::Allow { .. }
        ));
        assert!(matches!(
            store.decide("window_list", &json!({}), ApprovalMode::Auto),
            Decision::Allow { .. }
        ));
        assert!(matches!(
            store.decide("mouse_click", &json!({}), ApprovalMode::Ask),
            Decision::Ask { .. }
        ));
        assert!(matches!(
            store.decide("mouse_click", &json!({}), ApprovalMode::Auto),
            Decision::Allow { .. }
        ));
        assert!(matches!(
            store.decide("type_text", &json!({}), ApprovalMode::Auto),
            Decision::Allow { .. }
        ));
        let mut config = store.load();
        config.tools.insert("mouse_*".to_string(), "ask".to_string());
        store.save(&config).unwrap();
        assert!(matches!(
            store.decide("mouse_click", &json!({}), ApprovalMode::Auto),
            Decision::Ask { .. }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_rules_and_remember_persist() {
        let (store, dir) = temp_store();
        let mut config = store.load();
        config.tools.insert("file_write".to_string(), "ask".to_string());
        config.command_rules.push(CommandRule {
            pattern: "^git (status|diff|log)".to_string(),
            decision: "allow".to_string(),
        });
        store.save(&config).unwrap();
        assert!(matches!(
            store.decide("file_write", &json!({"path": "a"}), ApprovalMode::Auto),
            Decision::Ask { .. }
        ));
        assert!(matches!(
            store.decide(
                "terminal_run",
                &json!({"command": "git status"}),
                ApprovalMode::Ask
            ),
            Decision::Allow { .. }
        ));
        // Always-allow writes back to permissions.json.
        let source = store
            .remember("terminal_run", Some("npm run dev"), "always")
            .unwrap();
        assert_eq!(source, "user:always_rule");
        let reloaded = store.load();
        assert!(reloaded
            .command_rules
            .iter()
            .any(|rule| rule.decision == "allow" && rule.pattern.contains("npm")));
        assert!(matches!(
            store.decide(
                "terminal_run",
                &json!({"command": "npm run dev"}),
                ApprovalMode::Ask
            ),
            Decision::Allow { .. }
        ));
        // Session rule works in memory only.
        store.remember("file_delete", None, "session").unwrap();
        assert!(matches!(
            store.decide("file_delete", &json!({"path": "x"}), ApprovalMode::Auto),
            Decision::Allow { .. }
        ));
        assert!(store.load().tools.get("file_delete").map(String::as_str) == Some("ask"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_mcp_uses_server_policy_and_tool_rules() {
        let (store, dir) = temp_store();
        assert!(matches!(
            store.decide_external("mcp__p__ping", "ask", &json!({}), ApprovalMode::Auto),
            Decision::Ask { .. }
        ));
        assert!(matches!(
            store.decide_external("mcp__p__ping", "auto", &json!({}), ApprovalMode::Auto),
            Decision::Allow { .. }
        ));
        let mut config = store.load();
        config
            .tools
            .insert("mcp__p__*".to_string(), "deny".to_string());
        store.save(&config).unwrap();
        assert!(matches!(
            store.decide_external("mcp__p__ping", "auto", &json!({}), ApprovalMode::Auto),
            Decision::Deny { .. }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn env_and_secret_redaction() {
        assert!(is_sensitive_env_name("OPENAI_API_KEY"));
        assert!(is_sensitive_env_name("my_secret_value".replace("_value", "").as_str()));
        assert!(!is_sensitive_env_name("PATH"));
        let redacted = redact_secrets(
            "key=sk-1234567890 and tail",
            &["sk-1234567890".to_string()],
        );
        assert_eq!(redacted, "key=*** and tail");
    }
}
