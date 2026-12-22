use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::*;
use crate::skills::KEY_DISABLED_SKILLS;

const CONFIG_VERSION: u32 = 1;
const MODELS_FILE: &str = "models.json";
const MCP_FILE: &str = "mcp.json";
const SKILLS_FILE: &str = "skills.json";
const RULES_FILE: &str = "rules.json";
const GIT_SYNC_FILE: &str = "git_sync.json";
const LEGACY_GITHUB_FILE: &str = "github_sync.json";

fn default_version() -> u32 {
    CONFIG_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub active_provider_id: Option<String>,
    #[serde(default)]
    pub active_model_id: Option<String>,
    #[serde(default)]
    pub providers: Vec<ModelProvider>,
}

impl Default for ModelsFile {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            active_provider_id: None,
            active_model_id: None,
            providers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub servers: Vec<McpServer>,
}

impl Default for McpFile {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            servers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub disabled_skills: Vec<String>,
}

impl Default for SkillsFile {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            disabled_skills: Vec::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub disabled_rules: Vec<String>,
    #[serde(default = "default_true")]
    pub memory_user_enabled: bool,
    #[serde(default = "default_true")]
    pub memory_project_enabled: bool,
}

impl Default for RulesFile {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            disabled_rules: Vec::new(),
            memory_user_enabled: true,
            memory_project_enabled: true,
        }
    }
}

fn default_sync_branch() -> String {
    "main".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default = "default_sync_branch")]
    pub branch: String,
}

impl Default for GitSyncFile {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            username: String::new(),
            password: String::new(),
            email: String::new(),
            repo: String::new(),
            branch: default_sync_branch(),
        }
    }
}

fn pretty_json_bytes<T: Serialize>(value: &T) -> AppResult<Vec<u8>> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    Ok(text.into_bytes())
}

#[derive(Clone)]
pub struct ConfigStore {
    dir: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl ConfigStore {
    pub fn open(dir: &Path) -> AppResult<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            lock: Arc::new(Mutex::new(())),
        })
    }

    fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    fn with_lock<T>(&self, f: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        f()
    }

    fn read_file<T: DeserializeOwned + Default>(&self, file: &str) -> AppResult<T> {
        let path = self.path(file);
        if !path.exists() {
            return Ok(T::default());
        }
        let raw = std::fs::read_to_string(&path)?;
        if raw.trim().is_empty() {
            return Ok(T::default());
        }
        serde_json::from_str(&raw)
            .map_err(|error| AppError::msg(format!("{file} 解析失败：{error}")))
    }

    fn write_file<T: Serialize>(&self, file: &str, value: &T) -> AppResult<()> {
        let path = self.path(file);
        let mut text = serde_json::to_string_pretty(value)?;
        text.push('\n');
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        if let Err(error) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(error.into());
        }
        Ok(())
    }

    /// Writes config files from legacy SQLite data when they do not exist yet.
    pub fn migrate_from_db(&self, db: &Db) -> AppResult<()> {
        if !self.path(MODELS_FILE).exists() {
            let file = ModelsFile {
                version: CONFIG_VERSION,
                active_provider_id: db.get_setting(KEY_ACTIVE_MODEL_PROVIDER)?,
                active_model_id: db.get_setting(KEY_ACTIVE_MODEL_ID)?,
                providers: db.list_model_providers()?,
            };
            self.write_file(MODELS_FILE, &file)?;
        }
        if !self.path(MCP_FILE).exists() {
            let file = McpFile {
                version: CONFIG_VERSION,
                servers: db.list_mcp_servers()?,
            };
            self.write_file(MCP_FILE, &file)?;
        }
        if !self.path(SKILLS_FILE).exists() {
            let disabled_skills = db
                .get_setting(KEY_DISABLED_SKILLS)?
                .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                .unwrap_or_default();
            let file = SkillsFile {
                version: CONFIG_VERSION,
                disabled_skills,
            };
            self.write_file(SKILLS_FILE, &file)?;
        }
        Ok(())
    }

    // ---------- model providers ----------

    pub fn list_model_providers(&self) -> AppResult<Vec<ModelProvider>> {
        Ok(self.read_file::<ModelsFile>(MODELS_FILE)?.providers)
    }

    pub fn get_model_provider(&self, id: &str) -> AppResult<Option<ModelProvider>> {
        Ok(self
            .read_file::<ModelsFile>(MODELS_FILE)?
            .providers
            .into_iter()
            .find(|provider| provider.id == id))
    }

    pub fn insert_model_provider(
        &self,
        name: &str,
        api_type: &str,
        base_url: &str,
        api_key: &str,
        model_ids: &[String],
        model_names: &BTreeMap<String, String>,
        model_configs: &BTreeMap<String, ModelConfig>,
    ) -> AppResult<ModelProvider> {
        self.with_lock(|| {
            let mut file = self.read_file::<ModelsFile>(MODELS_FILE)?;
            let now = now_iso();
            let provider = ModelProvider {
                id: new_id(),
                name: name.to_string(),
                api_type: api_type.to_string(),
                base_url: base_url.to_string(),
                api_key: api_key.to_string(),
                model_ids: model_ids.to_vec(),
                model_names: model_names.clone(),
                model_configs: model_configs.clone(),
                created_at: now.clone(),
                updated_at: now,
            };
            file.providers.push(provider.clone());
            self.write_file(MODELS_FILE, &file)?;
            Ok(provider)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_model_provider(
        &self,
        id: &str,
        name: &str,
        api_type: &str,
        base_url: &str,
        api_key: Option<&str>,
        model_ids: &[String],
        model_names: &BTreeMap<String, String>,
        model_configs: &BTreeMap<String, ModelConfig>,
    ) -> AppResult<ModelProvider> {
        self.with_lock(|| {
            let mut file = self.read_file::<ModelsFile>(MODELS_FILE)?;
            let Some(provider) = file.providers.iter_mut().find(|item| item.id == id) else {
                return Err(AppError::msg("模型配置不存在或已被删除"));
            };
            provider.name = name.to_string();
            provider.api_type = api_type.to_string();
            provider.base_url = base_url.to_string();
            if let Some(api_key) = api_key {
                provider.api_key = api_key.to_string();
            }
            provider.model_ids = model_ids.to_vec();
            provider.model_names = model_names.clone();
            provider.model_configs = model_configs.clone();
            provider.updated_at = now_iso();
            let updated = provider.clone();
            self.write_file(MODELS_FILE, &file)?;
            Ok(updated)
        })
    }

    pub fn delete_model_provider(&self, id: &str) -> AppResult<()> {
        self.with_lock(|| {
            let mut file = self.read_file::<ModelsFile>(MODELS_FILE)?;
            file.providers.retain(|provider| provider.id != id);
            self.write_file(MODELS_FILE, &file)
        })
    }

    pub fn active_model_provider(&self) -> AppResult<Option<(ModelProvider, String)>> {
        let file = self.read_file::<ModelsFile>(MODELS_FILE)?;
        let providers = file.providers;
        if providers.is_empty() {
            return Ok(None);
        }
        if let (Some(provider_id), Some(model_id)) = (
            file.active_provider_id.as_deref(),
            file.active_model_id.as_deref(),
        ) && let Some(provider) = providers
            .iter()
            .find(|item| item.id == provider_id && item.model_ids.iter().any(|id| id == model_id))
        {
            return Ok(Some((provider.clone(), model_id.to_string())));
        }
        if let Some(model_id) = file.active_model_id.as_deref()
            && let Some(provider) = providers
                .iter()
                .find(|item| item.model_ids.iter().any(|id| id == model_id))
        {
            return Ok(Some((provider.clone(), model_id.to_string())));
        }
        let provider = &providers[0];
        let Some(model_id) = provider.model_ids.first() else {
            return Ok(None);
        };
        Ok(Some((provider.clone(), model_id.clone())))
    }

    pub fn set_active_model(&self, provider_id: &str, model_id: &str) -> AppResult<()> {
        self.with_lock(|| {
            let mut file = self.read_file::<ModelsFile>(MODELS_FILE)?;
            file.active_provider_id = Some(provider_id.to_string());
            file.active_model_id = Some(model_id.to_string());
            self.write_file(MODELS_FILE, &file)
        })
    }

    pub fn reconcile_active_model(&self) -> AppResult<Option<(ModelProvider, String)>> {
        self.with_lock(|| {
            let active = self.active_model_provider()?;
            let mut file = self.read_file::<ModelsFile>(MODELS_FILE)?;
            match &active {
                Some((provider, model_id)) => {
                    file.active_provider_id = Some(provider.id.clone());
                    file.active_model_id = Some(model_id.clone());
                }
                None => {
                    file.active_provider_id = None;
                    file.active_model_id = None;
                }
            }
            self.write_file(MODELS_FILE, &file)?;
            Ok(active)
        })
    }

    // ---------- external MCP servers ----------

    pub fn list_mcp_servers(&self) -> AppResult<Vec<McpServer>> {
        Ok(self.read_file::<McpFile>(MCP_FILE)?.servers)
    }

    pub fn get_mcp_server(&self, id: &str) -> AppResult<Option<McpServer>> {
        Ok(self
            .read_file::<McpFile>(MCP_FILE)?
            .servers
            .into_iter()
            .find(|server| server.id == id))
    }

    pub fn save_mcp_server(&self, server: &McpServer) -> AppResult<McpServer> {
        self.with_lock(|| {
            let mut file = self.read_file::<McpFile>(MCP_FILE)?;
            match file.servers.iter_mut().find(|item| item.id == server.id) {
                Some(slot) => *slot = server.clone(),
                None => file.servers.push(server.clone()),
            }
            self.write_file(MCP_FILE, &file)?;
            Ok(server.clone())
        })
    }

    pub fn delete_mcp_server(&self, id: &str) -> AppResult<()> {
        self.with_lock(|| {
            let mut file = self.read_file::<McpFile>(MCP_FILE)?;
            file.servers.retain(|server| server.id != id);
            self.write_file(MCP_FILE, &file)
        })
    }

    // ---------- skills config ----------

    pub fn disabled_skill_ids(&self) -> AppResult<HashSet<String>> {
        Ok(self
            .read_file::<SkillsFile>(SKILLS_FILE)?
            .disabled_skills
            .into_iter()
            .collect())
    }

    pub fn set_skill_enabled(&self, id: &str, enabled: bool) -> AppResult<()> {
        self.with_lock(|| {
            let mut file = self.read_file::<SkillsFile>(SKILLS_FILE)?;
            let mut ids: BTreeSet<String> = file.disabled_skills.into_iter().collect();
            if enabled {
                ids.remove(id);
            } else {
                ids.insert(id.to_string());
            }
            file.disabled_skills = ids.into_iter().collect();
            self.write_file(SKILLS_FILE, &file)
        })
    }

    // ---------- rules & memory config ----------

    pub fn disabled_rule_ids(&self) -> AppResult<HashSet<String>> {
        Ok(self
            .read_file::<RulesFile>(RULES_FILE)?
            .disabled_rules
            .into_iter()
            .collect())
    }

    pub fn set_rule_enabled(&self, id: &str, enabled: bool) -> AppResult<()> {
        self.with_lock(|| {
            let mut file = self.read_file::<RulesFile>(RULES_FILE)?;
            let mut ids: BTreeSet<String> = file.disabled_rules.into_iter().collect();
            if enabled {
                ids.remove(id);
            } else {
                ids.insert(id.to_string());
            }
            file.disabled_rules = ids.into_iter().collect();
            self.write_file(RULES_FILE, &file)
        })
    }

    pub fn memory_enabled(&self) -> AppResult<(bool, bool)> {
        let file = self.read_file::<RulesFile>(RULES_FILE)?;
        Ok((file.memory_user_enabled, file.memory_project_enabled))
    }

    pub fn set_memory_enabled(&self, scope: &str, enabled: bool) -> AppResult<()> {
        self.with_lock(|| {
            let mut file = self.read_file::<RulesFile>(RULES_FILE)?;
            match scope {
                "user" => file.memory_user_enabled = enabled,
                "project" => file.memory_project_enabled = enabled,
                _ => return Err(AppError::msg("未知的记忆作用域")),
            }
            self.write_file(RULES_FILE, &file)
        })
    }

    // ---------- git sync config ----------

    pub fn git_sync_config(&self) -> AppResult<GitSyncConfig> {
        // 兼容旧版 GitHub 同步配置。
        let file_name = if self.path(GIT_SYNC_FILE).exists() {
            GIT_SYNC_FILE
        } else {
            LEGACY_GITHUB_FILE
        };
        let file = self.read_file::<GitSyncFile>(file_name)?;
        Ok(GitSyncConfig {
            username: file.username,
            password: file.password,
            email: file.email,
            repo: file.repo,
            branch: if file.branch.trim().is_empty() {
                default_sync_branch()
            } else {
                file.branch
            },
        })
    }

    pub fn save_git_sync_config(&self, config: &GitSyncConfig) -> AppResult<()> {
        self.with_lock(|| {
            let file = GitSyncFile {
                version: CONFIG_VERSION,
                username: config.username.clone(),
                password: config.password.clone(),
                email: config.email.clone(),
                repo: config.repo.clone(),
                branch: if config.branch.trim().is_empty() {
                    default_sync_branch()
                } else {
                    config.branch.clone()
                },
            };
            self.write_file(GIT_SYNC_FILE, &file)
        })
    }

    /// Serializes the model, MCP and skill preference files for Git sync.
    pub fn export_sync_files(&self) -> AppResult<Vec<(String, Vec<u8>)>> {
        let models = self.read_file::<ModelsFile>(MODELS_FILE)?;
        let mcp = self.read_file::<McpFile>(MCP_FILE)?;
        let skills = self.read_file::<SkillsFile>(SKILLS_FILE)?;
        Ok(vec![
            ("models.json".to_string(), pretty_json_bytes(&models)?),
            ("mcp.json".to_string(), pretty_json_bytes(&mcp)?),
            ("skills.json".to_string(), pretty_json_bytes(&skills)?),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(prefix: &str) -> (ConfigStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("openwork-config-{prefix}-{}", new_id()));
        let store = ConfigStore::open(&dir).unwrap();
        (store, dir)
    }

    #[test]
    fn models_roundtrip_in_json_file_with_active_reconcile() {
        let (store, dir) = temp_store("models");
        let model_ids = vec!["gpt-4o".to_string()];
        let provider = store
            .insert_model_provider(
                "测试",
                API_TYPE_CHAT,
                "https://example.com/v1",
                "sk-test",
                &model_ids,
                &BTreeMap::new(),
                &BTreeMap::new(),
            )
            .unwrap();
        store.set_active_model(&provider.id, "gpt-4o").unwrap();
        let (active, model) = store.active_model_provider().unwrap().unwrap();
        assert_eq!(active.id, provider.id);
        assert_eq!(model, "gpt-4o");
        let raw = std::fs::read_to_string(dir.join(MODELS_FILE)).unwrap();
        assert!(raw.contains("https://example.com/v1"));
        store.delete_model_provider(&provider.id).unwrap();
        assert!(store.reconcile_active_model().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_and_skills_roundtrip_in_json_files() {
        let (store, dir) = temp_store("mcp-skills");
        let server = McpServer {
            id: "server-1".to_string(),
            name: "filesystem".to_string(),
            transport: MCP_TRANSPORT_STDIO.to_string(),
            command: "npx".to_string(),
            args: vec!["-y".to_string()],
            env: BTreeMap::new(),
            url: String::new(),
            headers: BTreeMap::new(),
            enabled: true,
            approval_policy: MCP_APPROVAL_ASK.to_string(),
            disabled_tools: Vec::new(),
            created_at: now_iso(),
            updated_at: now_iso(),
        };
        store.save_mcp_server(&server).unwrap();
        assert_eq!(store.list_mcp_servers().unwrap().len(), 1);
        assert!(dir.join(MCP_FILE).exists());
        store.set_skill_enabled("skill://global/a/SKILL.md", false).unwrap();
        assert!(store
            .disabled_skill_ids()
            .unwrap()
            .contains("skill://global/a/SKILL.md"));
        assert!(dir.join(SKILLS_FILE).exists());
        store.set_skill_enabled("skill://global/a/SKILL.md", true).unwrap();
        assert!(store.disabled_skill_ids().unwrap().is_empty());
        store.delete_mcp_server("server-1").unwrap();
        assert!(store.list_mcp_servers().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_sync_config_roundtrip_and_export() {
        let (store, dir) = temp_store("git");
        let config = GitSyncConfig {
            username: "acme".to_string(),
            password: "ghp_secret".to_string(),
            email: "acme@example.com".to_string(),
            repo: "https://git.example.com/acme/config.git".to_string(),
            branch: "sync".to_string(),
        };
        store.save_git_sync_config(&config).unwrap();
        let loaded = store.git_sync_config().unwrap();
        assert_eq!(loaded.password, "ghp_secret");
        assert_eq!(loaded.repo, "https://git.example.com/acme/config.git");
        let view = loaded.view();
        assert!(view.has_password);
        assert_eq!(view.password_hint.as_deref(), Some("••••cret"));
        let files = store.export_sync_files().unwrap();
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, vec!["models.json", "mcp.json", "skills.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_db_records_to_json_files() {
        let (store, dir) = temp_store("migrate");
        let db = Db::open_in_memory().unwrap();
        let provider = db
            .insert_model_provider(
                "旧模型",
                API_TYPE_CHAT,
                "https://example.com/v1",
                "sk-old",
                &["gpt-4o".to_string()],
                &BTreeMap::new(),
                &BTreeMap::new(),
            )
            .unwrap();
        db.set_active_model(&provider.id, "gpt-4o").unwrap();
        let server = McpServer {
            id: "old-server".to_string(),
            name: "old".to_string(),
            transport: MCP_TRANSPORT_HTTP.to_string(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            url: "https://example.com/mcp".to_string(),
            headers: BTreeMap::new(),
            enabled: true,
            approval_policy: MCP_APPROVAL_ASK.to_string(),
            disabled_tools: Vec::new(),
            created_at: now_iso(),
            updated_at: now_iso(),
        };
        db.save_mcp_server(&server).unwrap();
        db.set_setting(KEY_DISABLED_SKILLS, r#"["skill://global/x/SKILL.md"]"#)
            .unwrap();
        store.migrate_from_db(&db).unwrap();
        assert_eq!(store.list_model_providers().unwrap().len(), 1);
        assert_eq!(store.list_mcp_servers().unwrap().len(), 1);
        assert_eq!(store.disabled_skill_ids().unwrap().len(), 1);
        let (active, model) = store.active_model_provider().unwrap().unwrap();
        assert_eq!(active.id, provider.id);
        assert_eq!(model, "gpt-4o");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
