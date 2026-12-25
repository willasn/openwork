use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::error::{AppError, AppResult};
use crate::models::*;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            path: path.to_path_buf(),
        };
        db.init()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            path: PathBuf::from(":memory:"),
        };
        db.init()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn init(&self) -> AppResult<()> {
        let conn = self.conn();
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS model_providers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                api_type TEXT NOT NULL,
                base_url TEXT NOT NULL,
                api_key TEXT NOT NULL DEFAULT '',
                model_ids TEXT NOT NULL,
                model_names TEXT NOT NULL DEFAULT '{}',
                model_configs TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS mcp_servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                transport TEXT NOT NULL,
                command TEXT NOT NULL DEFAULT '',
                args TEXT NOT NULL DEFAULT '[]',
                env TEXT NOT NULL DEFAULT '{}',
                url TEXT NOT NULL DEFAULT '',
                headers TEXT NOT NULL DEFAULT '{}',
                enabled INTEGER NOT NULL DEFAULT 1,
                approval_policy TEXT NOT NULL DEFAULT 'ask',
                disabled_tools TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                workspace_id TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                context_summary TEXT,
                context_cutoff_seq INTEGER NOT NULL DEFAULT 0,
                worktree_path TEXT,
                worktree_branch TEXT,
                worktree_base TEXT,
                worktree_source TEXT,
                bot_id TEXT,
                routine_id TEXT,
                model_provider_id TEXT,
                model_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS workspaces (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                folders TEXT NOT NULL,
                icon TEXT NOT NULL,
                color TEXT NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                rule_provider TEXT NOT NULL DEFAULT 'openwork',
                include_agents INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS bots (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                icon TEXT NOT NULL DEFAULT 'bot',
                color TEXT NOT NULL DEFAULT '#3b82f6',
                persona TEXT NOT NULL DEFAULT '',
                workspace_id TEXT,
                abilities TEXT NOT NULL DEFAULT '{}',
                models TEXT NOT NULL DEFAULT '[]',
                default_model TEXT,
                image_model TEXT,
                video_model TEXT,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS bot_routines (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                prompt TEXT NOT NULL,
                schedule_kind TEXT NOT NULL,
                schedule_value TEXT NOT NULL,
                timezone TEXT NOT NULL,
                expires_at TEXT,
                enabled INTEGER NOT NULL DEFAULT 1,
                next_run_at TEXT NOT NULL,
                last_run_at TEXT,
                last_status TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_bot_routines_bot ON bot_routines(bot_id);
            CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                title TEXT NOT NULL,
                status TEXT NOT NULL,
                error TEXT,
                model TEXT,
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0,
                cached_tokens INTEGER NOT NULL DEFAULT 0,
                reasoning_tokens INTEGER NOT NULL DEFAULT 0,
                generation_ms INTEGER NOT NULL DEFAULT 0,
                first_token_ms INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                finished_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_tasks_session ON tasks(session_id, created_at);
            CREATE TABLE IF NOT EXISTS messages (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                task_id TEXT,
                role TEXT NOT NULL,
                content TEXT NOT NULL DEFAULT '',
                reasoning TEXT,
                tool_calls TEXT,
                tool_call_id TEXT,
                name TEXT,
                attachments TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, seq);
            CREATE TABLE IF NOT EXISTS task_steps (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
                session_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                status TEXT NOT NULL,
                detail TEXT,
                output TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_steps_task ON task_steps(task_id, seq);
            CREATE TABLE IF NOT EXISTS task_todos (
                task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                content TEXT NOT NULL,
                status TEXT NOT NULL,
                position INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (task_id, id)
            );
            CREATE TABLE IF NOT EXISTS task_file_changes (
                task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
                session_id TEXT NOT NULL,
                path TEXT NOT NULL,
                added INTEGER NOT NULL DEFAULT 0,
                removed INTEGER NOT NULL DEFAULT 0,
                baseline_exists INTEGER NOT NULL DEFAULT 0,
                snapshot_path TEXT,
                deleted INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (task_id, path)
            );
            CREATE INDEX IF NOT EXISTS idx_file_changes_session ON task_file_changes(session_id, updated_at);
            CREATE TABLE IF NOT EXISTS artifacts (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                task_id TEXT,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                relative_path TEXT NOT NULL,
                size INTEGER NOT NULL,
                mime TEXT NOT NULL,
                created_at TEXT NOT NULL,
                UNIQUE(session_id, path)
            );
            CREATE INDEX IF NOT EXISTS idx_artifacts_session ON artifacts(session_id, created_at);
            CREATE TABLE IF NOT EXISTS audit_log (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                session_id TEXT NOT NULL,
                task_id TEXT,
                tool TEXT NOT NULL,
                command TEXT NOT NULL,
                cwd TEXT NOT NULL,
                decision TEXT NOT NULL,
                rule_source TEXT,
                exit_code INTEGER,
                duration_ms INTEGER,
                output_preview TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_audit_session ON audit_log(session_id, seq);
            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                content,
                content='messages',
                content_rowid='seq',
                tokenize='trigram'
            );
            CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                INSERT INTO messages_fts(rowid, content) VALUES (new.seq, new.content);
            END;
            CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.seq, old.content);
            END;
            CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF content ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.seq, old.content);
                INSERT INTO messages_fts(rowid, content) VALUES (new.seq, new.content);
            END;",
        )?;
        let has_workspace_column = {
            let mut stmt = conn.prepare("PRAGMA table_info(sessions)")?;
            let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for column in columns {
                if column? == "workspace_id" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_workspace_column {
            conn.execute("ALTER TABLE sessions ADD COLUMN workspace_id TEXT", [])?;
        }
        if !Self::has_column(&conn, "sessions", "pinned")? {
            conn.execute(
                "ALTER TABLE sessions ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "workspaces", "pinned")? {
            conn.execute(
                "ALTER TABLE workspaces ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "workspaces", "rule_provider")? {
            conn.execute(
                "ALTER TABLE workspaces ADD COLUMN rule_provider TEXT NOT NULL DEFAULT 'openwork'",
                [],
            )?;
        }
        if !Self::has_column(&conn, "workspaces", "include_agents")? {
            conn.execute(
                "ALTER TABLE workspaces ADD COLUMN include_agents INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        if !Self::has_column(&conn, "sessions", "context_summary")? {
            conn.execute("ALTER TABLE sessions ADD COLUMN context_summary TEXT", [])?;
        }
        if !Self::has_column(&conn, "sessions", "context_cutoff_seq")? {
            conn.execute(
                "ALTER TABLE sessions ADD COLUMN context_cutoff_seq INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        for column in [
            "worktree_path",
            "worktree_branch",
            "worktree_base",
            "worktree_source",
            "bot_id",
            "routine_id",
            "model_provider_id",
            "model_id",
        ] {
            if !Self::has_column(&conn, "sessions", column)? {
                conn.execute(&format!("ALTER TABLE sessions ADD COLUMN {column} TEXT"), [])?;
            }
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_sessions_bot ON sessions(bot_id)",
            [],
        )?;
        if !Self::has_column(&conn, "bots", "models")? {
            conn.execute(
                "ALTER TABLE bots ADD COLUMN models TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        if !Self::has_column(&conn, "bots", "default_model")? {
            conn.execute("ALTER TABLE bots ADD COLUMN default_model TEXT", [])?;
        }
        if !Self::has_column(&conn, "bots", "image_model")? {
            conn.execute("ALTER TABLE bots ADD COLUMN image_model TEXT", [])?;
        }
        if !Self::has_column(&conn, "bots", "video_model")? {
            conn.execute("ALTER TABLE bots ADD COLUMN video_model TEXT", [])?;
        }
        if !Self::has_column(&conn, "messages", "reasoning")? {
            conn.execute("ALTER TABLE messages ADD COLUMN reasoning TEXT", [])?;
        }
        if !Self::has_column(&conn, "messages", "attachments")? {
            conn.execute("ALTER TABLE messages ADD COLUMN attachments TEXT", [])?;
        }
        if !Self::has_column(&conn, "audit_log", "rule_source")? {
            conn.execute("ALTER TABLE audit_log ADD COLUMN rule_source TEXT", [])?;
        }
        if !Self::has_column(&conn, "task_file_changes", "baseline_exists")? {
            conn.execute(
                "ALTER TABLE task_file_changes ADD COLUMN baseline_exists INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "task_file_changes", "snapshot_path")? {
            conn.execute(
                "ALTER TABLE task_file_changes ADD COLUMN snapshot_path TEXT",
                [],
            )?;
            conn.execute(
                "UPDATE task_file_changes SET snapshot_path = 'skipped' WHERE snapshot_path IS NULL",
                [],
            )?;
        }
        if !Self::has_column(&conn, "task_file_changes", "deleted")? {
            conn.execute(
                "ALTER TABLE task_file_changes ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "model")? {
            conn.execute("ALTER TABLE tasks ADD COLUMN model TEXT", [])?;
        }
        if !Self::has_column(&conn, "tasks", "input_tokens")? {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN input_tokens INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "output_tokens")? {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN output_tokens INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "cached_tokens")? {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN cached_tokens INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "reasoning_tokens")? {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN reasoning_tokens INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "generation_ms")? {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN generation_ms INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "first_token_ms")? {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN first_token_ms INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !Self::has_column(&conn, "tasks", "user_seq")? {
            conn.execute("ALTER TABLE tasks ADD COLUMN user_seq INTEGER", [])?;
        }
        let has_model_names_column = {
            let mut stmt = conn.prepare("PRAGMA table_info(model_providers)")?;
            let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for column in columns {
                if column? == "model_names" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_model_names_column {
            conn.execute(
                "ALTER TABLE model_providers ADD COLUMN model_names TEXT NOT NULL DEFAULT '{}'",
                [],
            )?;
        }
        let has_model_configs_column = {
            let mut stmt = conn.prepare("PRAGMA table_info(model_providers)")?;
            let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut found = false;
            for column in columns {
                if column? == "model_configs" {
                    found = true;
                    break;
                }
            }
            found
        };
        if !has_model_configs_column {
            let has_legacy_contexts_column = {
                let mut stmt = conn.prepare("PRAGMA table_info(model_providers)")?;
                let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
                let mut found = false;
                for column in columns {
                    if column? == "model_contexts" {
                        found = true;
                        break;
                    }
                }
                found
            };
            if has_legacy_contexts_column {
                conn.execute(
                    "ALTER TABLE model_providers RENAME COLUMN model_contexts TO model_configs",
                    [],
                )?;
            } else {
                conn.execute(
                    "ALTER TABLE model_providers ADD COLUMN model_configs TEXT NOT NULL DEFAULT '{}'",
                    [],
                )?;
            }
        }
        Self::migrate_legacy_model_settings(&conn)?;
        Self::migrate_automations(&conn)?;
        Self::backfill_temp_generation_artifacts(&conn)?;
        Ok(())
    }

    fn backfill_temp_generation_artifacts(conn: &Connection) -> AppResult<()> {
        let rows: Vec<(String, String, String)> = {
            let mut stmt = conn.prepare(
                "SELECT session_id, task_id, output FROM task_steps
                 WHERE status = 'completed' AND name IN ('generate_image', 'generate_video')
                   AND output LIKE '%openwork-generated%'",
            )?;
            let mapped = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        let temp_generated = std::env::temp_dir().join("openwork-generated");
        let mut pending = Vec::new();
        for (session_id, task_id, output) in rows {
            for line in output.lines() {
                let Some(raw) = line.trim().strip_prefix("- ") else {
                    continue;
                };
                let Some((path_text, _)) = raw.rsplit_once('（') else {
                    continue;
                };
                let path = PathBuf::from(path_text.trim());
                if !path.starts_with(&temp_generated) || !path.is_file() {
                    continue;
                }
                pending.push((session_id.clone(), task_id.clone(), path));
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        let now = now_iso();
        let tx = conn.unchecked_transaction()?;
        for (session_id, task_id, path) in pending {
            let path_text = path.to_string_lossy().to_string();
            let exists: Option<String> = tx
                .query_row(
                    "SELECT id FROM artifacts WHERE session_id = ?1 AND path = ?2",
                    params![session_id, path_text],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                continue;
            }
            let name = path
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_else(|| path_text.clone());
            let size = std::fs::metadata(&path)
                .map(|meta| meta.len() as i64)
                .unwrap_or(0);
            let mime = crate::attachments::mime_for_name(&name);
            tx.execute(
                "INSERT INTO artifacts(id, session_id, task_id, name, path, relative_path, size, mime, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, ?8)",
                params![new_id(), session_id, task_id, name, path_text, size, mime, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn migrate_automations(conn: &Connection) -> AppResult<()> {
        let exists: Option<String> = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='automations'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(());
        }
        let rows: Vec<_> = {
            let mut stmt = conn.prepare(
                "SELECT id,name,prompt,workspace_id,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at FROM automations",
            )?;
            let mapped = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, i64>(8)? != 0,
                    row.get::<_, String>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, String>(12)?,
                    row.get::<_, String>(13)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        let tx = conn.unchecked_transaction()?;
        for (
            _old_id,
            name,
            prompt,
            workspace_id,
            schedule_kind,
            schedule_value,
            timezone,
            expires_at,
            enabled,
            next_run_at,
            last_run_at,
            last_status,
            created_at,
            updated_at,
        ) in rows
        {
            let bot_id = new_id();
            tx.execute(
                "INSERT INTO bots(id,name,title,icon,color,persona,workspace_id,abilities,enabled,created_at,updated_at) VALUES(?1,?2,'','bot','#3b82f6','',?3,'{}',?4,?5,?6)",
                params![bot_id, name, workspace_id, enabled as i64, created_at, updated_at],
            )?;
            tx.execute(
                "INSERT INTO bot_routines(id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at) VALUES(?1,?2,'定时任务',?3,?4,?5,?6,?7,1,?8,?9,?10,?11,?12)",
                params![
                    new_id(),
                    bot_id,
                    prompt,
                    schedule_kind,
                    schedule_value,
                    timezone,
                    expires_at,
                    next_run_at,
                    last_run_at,
                    last_status,
                    created_at,
                    updated_at
                ],
            )?;
        }
        tx.execute("DROP TABLE automations", [])?;
        tx.commit()?;
        Ok(())
    }

    fn has_column(conn: &Connection, table: &str, column: &str) -> AppResult<bool> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let columns = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for name in columns {
            if name? == column {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn migrate_legacy_model_settings(conn: &Connection) -> AppResult<()> {
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM model_providers", [], |row| row.get(0))?;
        if count > 0 {
            return Ok(());
        }
        let read = |key: &str| -> AppResult<Option<String>> {
            Ok(conn
                .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |row| {
                    row.get(0)
                })
                .optional()?)
        };
        let model = read("provider_model")?.unwrap_or_default();
        let model = model.trim();
        if model.is_empty() {
            return Ok(());
        }
        let base_url = read("provider_base_url")?
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
        let api_key = read("provider_api_key")?.unwrap_or_default();
        let now = now_iso();
        let id = new_id();
        conn.execute(
            "INSERT INTO model_providers(id, name, api_type, base_url, api_key, model_ids, model_names, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                "自定义模型",
                API_TYPE_CHAT,
                base_url.trim().trim_end_matches('/'),
                api_key,
                serde_json::to_string(&vec![model.to_string()])?,
                "{}",
                now,
                now
            ],
        )?;
        for (key, value) in [
            (KEY_ACTIVE_MODEL_PROVIDER, id.as_str()),
            (KEY_ACTIVE_MODEL_ID, model),
        ] {
            conn.execute(
                "INSERT INTO settings(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
        }
        Ok(())
    }

    // ---------- workspaces ----------

    fn workspace_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Workspace> {
        let folders_raw: String = row.get(2)?;
        let folders = serde_json::from_str(&folders_raw).unwrap_or_default();
        let providers_raw: String = row.get(6)?;
        Ok(Workspace {
            id: row.get(0)?,
            name: row.get(1)?,
            folders,
            icon: row.get(3)?,
            color: row.get(4)?,
            pinned: row.get(5)?,
            rule_providers: crate::rules::providers_from_storage(&providers_raw),
            include_agents: row.get(7)?,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
        })
    }

    pub fn list_workspaces(&self) -> AppResult<Vec<Workspace>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, folders, icon, color, pinned, rule_provider, include_agents, created_at, updated_at
             FROM workspaces ORDER BY pinned DESC, created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], Self::workspace_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_workspace(&self, id: &str) -> AppResult<Option<Workspace>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id, name, folders, icon, color, pinned, rule_provider, include_agents, created_at, updated_at
                 FROM workspaces WHERE id = ?1",
                params![id],
                Self::workspace_from_row,
            )
            .optional()?)
    }

    pub fn create_workspace(
        &self,
        name: &str,
        folders: &[String],
        icon: &str,
        color: &str,
        rule_providers: &[String],
        include_agents: bool,
    ) -> AppResult<Workspace> {
        let now = now_iso();
        let workspace = Workspace {
            id: new_id(),
            name: name.to_string(),
            folders: folders.to_vec(),
            icon: icon.to_string(),
            color: color.to_string(),
            pinned: false,
            rule_providers: rule_providers.to_vec(),
            include_agents,
            created_at: now.clone(),
            updated_at: now,
        };
        let folders_raw = serde_json::to_string(&workspace.folders)?;
        let providers_raw = crate::rules::providers_to_storage(&workspace.rule_providers);
        let conn = self.conn();
        conn.execute(
            "INSERT INTO workspaces(id, name, folders, icon, color, pinned, rule_provider, include_agents, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                workspace.id,
                workspace.name,
                folders_raw,
                workspace.icon,
                workspace.color,
                workspace.pinned as i64,
                providers_raw,
                workspace.include_agents as i64,
                workspace.created_at,
                workspace.updated_at
            ],
        )?;
        Ok(workspace)
    }

    pub fn update_workspace(
        &self,
        id: &str,
        name: &str,
        folders: &[String],
        icon: &str,
        color: &str,
        rule_providers: &[String],
        include_agents: bool,
    ) -> AppResult<Workspace> {
        let folders_raw = serde_json::to_string(folders)?;
        let providers_raw = crate::rules::providers_to_storage(rule_providers);
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE workspaces SET name = ?1, folders = ?2, icon = ?3, color = ?4, rule_provider = ?5, include_agents = ?6, updated_at = ?7 WHERE id = ?8",
                params![
                    name,
                    folders_raw,
                    icon,
                    color,
                    providers_raw,
                    include_agents as i64,
                    now_iso(),
                    id
                ],
            )?;
            if changed == 0 {
                return Err(AppError::msg("工作区不存在"));
            }
        }
        self.get_workspace(id)?
            .ok_or_else(|| AppError::msg("工作区不存在"))
    }

    pub fn set_workspace_pinned(&self, id: &str, pinned: bool) -> AppResult<Workspace> {
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE workspaces SET pinned = ?1 WHERE id = ?2",
                params![pinned as i64, id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("工作区不存在"));
            }
        }
        self.get_workspace(id)?
            .ok_or_else(|| AppError::msg("工作区不存在"))
    }

    #[cfg(test)]
    pub fn set_workspace_rule_provider(&self, id: &str, provider: &str) -> AppResult<Workspace> {
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE workspaces SET rule_provider = ?1, updated_at = ?2 WHERE id = ?3",
                params![provider, now_iso(), id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("工作区不存在"));
            }
        }
        self.get_workspace(id)?
            .ok_or_else(|| AppError::msg("工作区不存在"))
    }

    pub fn delete_workspace(&self, id: &str) -> AppResult<()> {
        let conn = self.conn();
        let changed = conn.execute("DELETE FROM workspaces WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(AppError::msg("工作区不存在"));
        }
        conn.execute(
            "UPDATE sessions SET workspace_id = NULL WHERE workspace_id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn has_active_tasks(&self) -> AppResult<bool> {
        let conn = self.conn();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE status IN (?1, ?2)",
            params![TASK_RUNNING, TASK_WAITING_APPROVAL],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    // ---------- settings ----------

    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    // ---------- model providers ----------

    fn model_provider_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelProvider> {
        let model_ids_raw: String = row.get(5)?;
        let model_ids = serde_json::from_str(&model_ids_raw).unwrap_or_default();
        let model_names_raw: String = row.get(6)?;
        let model_names = serde_json::from_str(&model_names_raw).unwrap_or_default();
        let model_configs_raw: String = row.get(7)?;
        let model_configs = serde_json::from_str(&model_configs_raw).unwrap_or_default();
        Ok(ModelProvider {
            id: row.get(0)?,
            name: row.get(1)?,
            api_type: row.get(2)?,
            base_url: row.get(3)?,
            api_key: row.get(4)?,
            model_ids,
            model_names,
            model_configs,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
        })
    }

    pub fn list_model_providers(&self) -> AppResult<Vec<ModelProvider>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, api_type, base_url, api_key, model_ids, model_names, model_configs, created_at, updated_at
             FROM model_providers ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], Self::model_provider_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_model_provider(&self, id: &str) -> AppResult<Option<ModelProvider>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id, name, api_type, base_url, api_key, model_ids, model_names, model_configs, created_at, updated_at
                 FROM model_providers WHERE id = ?1",
                params![id],
                Self::model_provider_from_row,
            )
            .optional()?)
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
        let conn = self.conn();
        conn.execute(
            "INSERT INTO model_providers(id, name, api_type, base_url, api_key, model_ids, model_names, model_configs, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                provider.id,
                provider.name,
                provider.api_type,
                provider.base_url,
                provider.api_key,
                serde_json::to_string(&provider.model_ids)?,
                serde_json::to_string(&provider.model_names)?,
                serde_json::to_string(&provider.model_configs)?,
                provider.created_at,
                provider.updated_at
            ],
        )?;
        Ok(provider)
    }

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
        let now = now_iso();
        let model_ids_raw = serde_json::to_string(model_ids)?;
        let model_names_raw = serde_json::to_string(model_names)?;
        let model_configs_raw = serde_json::to_string(model_configs)?;
        {
            let conn = self.conn();
            let changed = match api_key {
                Some(api_key) => conn.execute(
                    "UPDATE model_providers SET name = ?1, api_type = ?2, base_url = ?3, api_key = ?4,
                            model_ids = ?5, model_names = ?6, model_configs = ?7, updated_at = ?8 WHERE id = ?9",
                    params![
                        name,
                        api_type,
                        base_url,
                        api_key,
                        model_ids_raw,
                        model_names_raw,
                        model_configs_raw,
                        now,
                        id
                    ],
                )?,
                None => conn.execute(
                    "UPDATE model_providers SET name = ?1, api_type = ?2, base_url = ?3,
                            model_ids = ?4, model_names = ?5, model_configs = ?6, updated_at = ?7 WHERE id = ?8",
                    params![
                        name,
                        api_type,
                        base_url,
                        model_ids_raw,
                        model_names_raw,
                        model_configs_raw,
                        now,
                        id
                    ],
                )?,
            };
            if changed == 0 {
                return Err(AppError::msg("模型配置不存在或已被删除"));
            }
        }
        self.get_model_provider(id)?
            .ok_or_else(|| AppError::msg("模型配置不存在"))
    }

    pub fn delete_model_provider(&self, id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM model_providers WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- external MCP servers ----------

    fn mcp_server_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<McpServer> {
        Ok(McpServer {
            id: row.get(0)?,
            name: row.get(1)?,
            transport: row.get(2)?,
            command: row.get(3)?,
            args: row
                .get::<_, String>(4)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default(),
            env: row
                .get::<_, String>(5)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default(),
            url: row.get(6)?,
            headers: row
                .get::<_, String>(7)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default(),
            enabled: row.get::<_, i64>(8)? != 0,
            approval_policy: row.get(9)?,
            disabled_tools: row
                .get::<_, String>(10)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default(),
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
        })
    }

    const MCP_SERVER_COLUMNS: &'static str = "id, name, transport, command, args, env, url, headers, enabled, approval_policy, disabled_tools, created_at, updated_at";

    pub fn list_mcp_servers(&self) -> AppResult<Vec<McpServer>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT {} FROM mcp_servers ORDER BY created_at ASC, rowid ASC",
            Self::MCP_SERVER_COLUMNS
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], Self::mcp_server_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_mcp_server(&self, id: &str) -> AppResult<Option<McpServer>> {
        let conn = self.conn();
        let sql = format!(
            "SELECT {} FROM mcp_servers WHERE id = ?1",
            Self::MCP_SERVER_COLUMNS
        );
        Ok(conn
            .query_row(&sql, params![id], Self::mcp_server_from_row)
            .optional()?)
    }

    pub fn save_mcp_server(&self, server: &McpServer) -> AppResult<McpServer> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO mcp_servers(id, name, transport, command, args, env, url, headers, enabled, approval_policy, disabled_tools, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                transport = excluded.transport,
                command = excluded.command,
                args = excluded.args,
                env = excluded.env,
                url = excluded.url,
                headers = excluded.headers,
                enabled = excluded.enabled,
                approval_policy = excluded.approval_policy,
                disabled_tools = excluded.disabled_tools,
                updated_at = excluded.updated_at",
            params![
                server.id,
                server.name,
                server.transport,
                server.command,
                serde_json::to_string(&server.args)?,
                serde_json::to_string(&server.env)?,
                server.url,
                serde_json::to_string(&server.headers)?,
                if server.enabled { 1 } else { 0 },
                server.approval_policy,
                serde_json::to_string(&server.disabled_tools)?,
                server.created_at,
                server.updated_at,
            ],
        )?;
        Ok(server.clone())
    }

    pub fn delete_mcp_server(&self, id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM mcp_servers WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Resolves the currently active (provider, model id), falling back to the
    /// first available provider/model when the stored selection is stale.
    pub fn active_model_provider(&self) -> AppResult<Option<(ModelProvider, String)>> {
        let providers = self.list_model_providers()?;
        if providers.is_empty() {
            return Ok(None);
        }
        let active_provider_id = self.get_setting(KEY_ACTIVE_MODEL_PROVIDER)?;
        let active_model_id = self.get_setting(KEY_ACTIVE_MODEL_ID)?;
        if let Some(provider_id) = active_provider_id.as_deref()
            && let Some(model_id) = active_model_id.as_deref()
            && let Some(provider) = providers
                .iter()
                .find(|item| item.id == provider_id && item.model_ids.iter().any(|id| id == model_id))
        {
            return Ok(Some((provider.clone(), model_id.to_string())));
        }
        if let Some(model_id) = active_model_id.as_deref()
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
        self.set_setting(KEY_ACTIVE_MODEL_PROVIDER, provider_id)?;
        self.set_setting(KEY_ACTIVE_MODEL_ID, model_id)?;
        Ok(())
    }

    pub fn reconcile_active_model(&self) -> AppResult<Option<(ModelProvider, String)>> {
        let active = self.active_model_provider()?;
        match &active {
            Some((provider, model_id)) => self.set_active_model(&provider.id, model_id)?,
            None => {
                self.delete_setting(KEY_ACTIVE_MODEL_PROVIDER)?;
                self.delete_setting(KEY_ACTIVE_MODEL_ID)?;
            }
        }
        Ok(active)
    }

    // ---------- bots ----------

    fn bot_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bot> {
        let abilities_raw: String = row.get(7)?;
        let models_raw: String = row.get(11)?;
        let default_model_raw: Option<String> = row.get(12)?;
        let image_model_raw: Option<String> = row.get(13)?;
        let video_model_raw: Option<String> = row.get(14)?;
        Ok(Bot {
            id: row.get(0)?,
            name: row.get(1)?,
            title: row.get(2)?,
            icon: row.get(3)?,
            color: row.get(4)?,
            persona: row.get(5)?,
            workspace_id: row.get(6)?,
            abilities: serde_json::from_str::<BotAbilities>(&abilities_raw).unwrap_or_default(),
            models: serde_json::from_str::<Vec<ModelRef>>(&models_raw).unwrap_or_default(),
            default_model: default_model_raw
                .and_then(|raw| serde_json::from_str::<ModelRef>(&raw).ok()),
            image_model: image_model_raw
                .and_then(|raw| serde_json::from_str::<ModelRef>(&raw).ok()),
            video_model: video_model_raw
                .and_then(|raw| serde_json::from_str::<ModelRef>(&raw).ok()),
            enabled: row.get::<_, i64>(8)? != 0,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
        })
    }

    fn bot_routine_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotRoutine> {
        Ok(BotRoutine {
            id: row.get(0)?,
            bot_id: row.get(1)?,
            name: row.get(2)?,
            prompt: row.get(3)?,
            schedule_kind: row.get(4)?,
            schedule_value: row.get(5)?,
            timezone: row.get(6)?,
            expires_at: row.get(7)?,
            enabled: row.get::<_, i64>(8)? != 0,
            next_run_at: row.get(9)?,
            last_run_at: row.get(10)?,
            last_status: row.get(11)?,
            created_at: row.get(12)?,
            updated_at: row.get(13)?,
        })
    }

    pub fn list_bots(&self) -> AppResult<Vec<Bot>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id,name,title,icon,color,persona,workspace_id,abilities,enabled,created_at,updated_at,models,default_model,image_model,video_model FROM bots ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], Self::bot_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_bot(&self, id: &str) -> AppResult<Option<Bot>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT id,name,title,icon,color,persona,workspace_id,abilities,enabled,created_at,updated_at,models,default_model,image_model,video_model FROM bots WHERE id=?1",
            params![id],
            Self::bot_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_bot_routines(&self, bot_id: &str) -> AppResult<Vec<BotRoutine>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at FROM bot_routines WHERE bot_id=?1 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![bot_id], Self::bot_routine_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn list_all_bot_routines(&self) -> AppResult<Vec<BotRoutine>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at FROM bot_routines ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], Self::bot_routine_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_bot_routine(&self, id: &str) -> AppResult<Option<BotRoutine>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at FROM bot_routines WHERE id=?1",
            params![id],
            Self::bot_routine_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn save_bot(&self, input: &BotInput, next_runs: &[String]) -> AppResult<Bot> {
        let now = now_iso();
        let id = input.id.clone().unwrap_or_else(new_id);
        let icon = input
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("bot");
        let color = input
            .color
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("#3b82f6");
        let abilities = serde_json::to_string(&input.abilities)?;
        let models = serde_json::to_string(&input.models)?;
        let default_model = input
            .default_model
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let image_model = input
            .image_model
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let video_model = input
            .video_model
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO bots(id,name,title,icon,color,persona,workspace_id,abilities,models,default_model,image_model,video_model,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14) ON CONFLICT(id) DO UPDATE SET name=excluded.name,title=excluded.title,icon=excluded.icon,color=excluded.color,persona=excluded.persona,workspace_id=excluded.workspace_id,abilities=excluded.abilities,models=excluded.models,default_model=excluded.default_model,image_model=excluded.image_model,video_model=excluded.video_model,enabled=excluded.enabled,updated_at=excluded.updated_at",
            params![
                id,
                input.name,
                input.title,
                icon,
                color,
                input.persona,
                input.workspace_id,
                abilities,
                models,
                default_model,
                image_model,
                video_model,
                input.enabled as i64,
                now
            ],
        )?;
        let mut keep_ids: Vec<String> = Vec::new();
        for (index, routine) in input.routines.iter().enumerate() {
            let routine_id = routine
                .id
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(new_id);
            let next_run = next_runs.get(index).cloned().unwrap_or_else(|| now.clone());
            tx.execute(
                "INSERT INTO bot_routines(id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11) ON CONFLICT(id) DO UPDATE SET bot_id=excluded.bot_id,name=excluded.name,prompt=excluded.prompt,schedule_kind=excluded.schedule_kind,schedule_value=excluded.schedule_value,timezone=excluded.timezone,expires_at=excluded.expires_at,enabled=excluded.enabled,next_run_at=excluded.next_run_at,updated_at=excluded.updated_at",
                params![
                    routine_id,
                    id,
                    routine.name,
                    routine.prompt,
                    routine.schedule_kind,
                    routine.schedule_value,
                    routine.timezone,
                    routine.expires_at,
                    routine.enabled as i64,
                    next_run,
                    now
                ],
            )?;
            keep_ids.push(routine_id);
        }
        if keep_ids.is_empty() {
            tx.execute("DELETE FROM bot_routines WHERE bot_id=?1", params![id])?;
        } else {
            let placeholders = vec!["?"; keep_ids.len()].join(",");
            let sql = format!(
                "DELETE FROM bot_routines WHERE bot_id=? AND id NOT IN ({placeholders})"
            );
            let mut values: Vec<String> = vec![id.clone()];
            values.extend(keep_ids.iter().cloned());
            tx.execute(&sql, params_from_iter(values.iter()))?;
        }
        tx.commit()?;
        conn.query_row(
            "SELECT id,name,title,icon,color,persona,workspace_id,abilities,enabled,created_at,updated_at,models,default_model,image_model,video_model FROM bots WHERE id=?1",
            params![id],
            Self::bot_from_row,
        )
        .map_err(Into::into)
    }

    pub fn delete_bot(&self, id: &str) -> AppResult<()> {
        self.conn()
            .execute("DELETE FROM bots WHERE id=?1", params![id])?;
        Ok(())
    }

    /// Replaces the local bot configuration with the merged synced snapshot.
    pub fn apply_synced_bots(&self, bots: &[(Bot, Vec<BotRoutine>)]) -> AppResult<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut bot_ids: Vec<String> = Vec::new();
        let mut routine_ids: Vec<String> = Vec::new();
        for (bot, routines) in bots {
            bot_ids.push(bot.id.clone());
            let abilities = serde_json::to_string(&bot.abilities)?;
            let models = serde_json::to_string(&bot.models)?;
            let default_model = bot
                .default_model
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            let image_model = bot
                .image_model
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            let video_model = bot
                .video_model
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            tx.execute(
                "INSERT INTO bots(id,name,title,icon,color,persona,workspace_id,abilities,models,default_model,image_model,video_model,enabled,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15) ON CONFLICT(id) DO UPDATE SET name=excluded.name,title=excluded.title,icon=excluded.icon,color=excluded.color,persona=excluded.persona,workspace_id=excluded.workspace_id,abilities=excluded.abilities,models=excluded.models,default_model=excluded.default_model,image_model=excluded.image_model,video_model=excluded.video_model,enabled=excluded.enabled,created_at=excluded.created_at,updated_at=excluded.updated_at",
                params![
                    bot.id,
                    bot.name,
                    bot.title,
                    bot.icon,
                    bot.color,
                    bot.persona,
                    bot.workspace_id,
                    abilities,
                    models,
                    default_model,
                    image_model,
                    video_model,
                    bot.enabled as i64,
                    bot.created_at,
                    bot.updated_at
                ],
            )?;
            for routine in routines {
                routine_ids.push(routine.id.clone());
                tx.execute(
                    "INSERT INTO bot_routines(id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14) ON CONFLICT(id) DO UPDATE SET bot_id=excluded.bot_id,name=excluded.name,prompt=excluded.prompt,schedule_kind=excluded.schedule_kind,schedule_value=excluded.schedule_value,timezone=excluded.timezone,expires_at=excluded.expires_at,enabled=excluded.enabled,next_run_at=excluded.next_run_at,last_run_at=excluded.last_run_at,last_status=excluded.last_status,created_at=excluded.created_at,updated_at=excluded.updated_at",
                    params![
                        routine.id,
                        bot.id,
                        routine.name,
                        routine.prompt,
                        routine.schedule_kind,
                        routine.schedule_value,
                        routine.timezone,
                        routine.expires_at,
                        routine.enabled as i64,
                        routine.next_run_at,
                        routine.last_run_at,
                        routine.last_status,
                        routine.created_at,
                        routine.updated_at
                    ],
                )?;
            }
        }
        if routine_ids.is_empty() {
            tx.execute("DELETE FROM bot_routines", [])?;
        } else {
            let placeholders = vec!["?"; routine_ids.len()].join(",");
            tx.execute(
                &format!("DELETE FROM bot_routines WHERE id NOT IN ({placeholders})"),
                params_from_iter(routine_ids.iter()),
            )?;
        }
        if bot_ids.is_empty() {
            tx.execute("DELETE FROM bots", [])?;
        } else {
            let placeholders = vec!["?"; bot_ids.len()].join(",");
            tx.execute(
                &format!("DELETE FROM bots WHERE id NOT IN ({placeholders})"),
                params_from_iter(bot_ids.iter()),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn detach_bots_workspace(&self, workspace_id: &str) -> AppResult<()> {
        self.conn().execute(
            "UPDATE bots SET workspace_id=NULL, updated_at=?1 WHERE workspace_id=?2",
            params![now_iso(), workspace_id],
        )?;
        Ok(())
    }

    pub fn set_bot_enabled(&self, id: &str, enabled: bool) -> AppResult<Bot> {
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE bots SET enabled=?1, updated_at=?2 WHERE id=?3",
            params![enabled as i64, now_iso(), id],
        )?;
        if changed == 0 {
            return Err(AppError::msg("机器人不存在"));
        }
        conn.query_row(
            "SELECT id,name,title,icon,color,persona,workspace_id,abilities,enabled,created_at,updated_at,models,default_model,image_model,video_model FROM bots WHERE id=?1",
            params![id],
            Self::bot_from_row,
        )
        .map_err(Into::into)
    }

    pub fn apply_bot_routine_updates(
        &self,
        updates: &[(String, bool, Option<String>)],
    ) -> AppResult<()> {
        let conn = self.conn();
        let now = now_iso();
        let tx = conn.unchecked_transaction()?;
        for (routine_id, enabled, next_run) in updates {
            match next_run {
                Some(next) => {
                    tx.execute(
                        "UPDATE bot_routines SET enabled=?1, next_run_at=?2, updated_at=?3 WHERE id=?4",
                        params![*enabled as i64, next, now, routine_id],
                    )?;
                }
                None => {
                    tx.execute(
                        "UPDATE bot_routines SET enabled=?1, updated_at=?2 WHERE id=?3",
                        params![*enabled as i64, now, routine_id],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_bot_routine_enabled(
        &self,
        id: &str,
        enabled: bool,
        next_run_at: Option<&str>,
    ) -> AppResult<BotRoutine> {
        let conn = self.conn();
        let changed = match next_run_at {
            Some(next) => conn.execute(
                "UPDATE bot_routines SET enabled=?1, next_run_at=?2, updated_at=?3 WHERE id=?4",
                params![enabled as i64, next, now_iso(), id],
            )?,
            None => conn.execute(
                "UPDATE bot_routines SET enabled=?1, updated_at=?2 WHERE id=?3",
                params![enabled as i64, now_iso(), id],
            )?,
        };
        if changed == 0 {
            return Err(AppError::msg("日程不存在"));
        }
        conn.query_row(
            "SELECT id,bot_id,name,prompt,schedule_kind,schedule_value,timezone,expires_at,enabled,next_run_at,last_run_at,last_status,created_at,updated_at FROM bot_routines WHERE id=?1",
            params![id],
            Self::bot_routine_from_row,
        )
        .map_err(Into::into)
    }

    pub fn due_bot_routines(&self, now: &str) -> AppResult<Vec<(Bot, BotRoutine)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT b.id,b.name,b.title,b.icon,b.color,b.persona,b.workspace_id,b.abilities,b.enabled,b.created_at,b.updated_at,b.models,b.default_model,b.image_model,b.video_model,
                    r.id,r.bot_id,r.name,r.prompt,r.schedule_kind,r.schedule_value,r.timezone,r.expires_at,r.enabled,r.next_run_at,r.last_run_at,r.last_status,r.created_at,r.updated_at
             FROM bot_routines r JOIN bots b ON r.bot_id = b.id
             WHERE b.enabled=1 AND r.enabled=1 AND r.next_run_at<=?1 AND (r.expires_at IS NULL OR r.expires_at>=?1)
             ORDER BY r.next_run_at ASC",
        )?;
        let rows = stmt.query_map(params![now], |row| {
            let bot = Self::bot_from_row(row)?;
            let routine = BotRoutine {
                id: row.get(15)?,
                bot_id: row.get(16)?,
                name: row.get(17)?,
                prompt: row.get(18)?,
                schedule_kind: row.get(19)?,
                schedule_value: row.get(20)?,
                timezone: row.get(21)?,
                expires_at: row.get(22)?,
                enabled: row.get::<_, i64>(23)? != 0,
                next_run_at: row.get(24)?,
                last_run_at: row.get(25)?,
                last_status: row.get(26)?,
                created_at: row.get(27)?,
                updated_at: row.get(28)?,
            };
            Ok((bot, routine))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn mark_bot_routine_run(&self, id: &str, next: &str, status: &str) -> AppResult<()> {
        self.conn().execute(
            "UPDATE bot_routines SET last_run_at=?1,next_run_at=?2,last_status=?3,updated_at=?1 WHERE id=?4",
            params![now_iso(), next, status, id],
        )?;
        Ok(())
    }

    pub fn set_bot_routine_status(&self, id: &str, status: &str) -> AppResult<()> {
        self.conn().execute(
            "UPDATE bot_routines SET last_run_at=?1,last_status=?2,updated_at=?1 WHERE id=?3",
            params![now_iso(), status, id],
        )?;
        Ok(())
    }

    // ---------- sessions ----------

    pub fn create_session(&self, title: &str, workspace_id: Option<&str>) -> AppResult<Session> {
        self.insert_session(title, workspace_id, None, None)
    }

    pub fn create_bot_session(
        &self,
        title: &str,
        workspace_id: Option<&str>,
        bot_id: &str,
        routine_id: Option<&str>,
    ) -> AppResult<Session> {
        self.insert_session(title, workspace_id, Some(bot_id), routine_id)
    }

    fn insert_session(
        &self,
        title: &str,
        workspace_id: Option<&str>,
        bot_id: Option<&str>,
        routine_id: Option<&str>,
    ) -> AppResult<Session> {
        let now = now_iso();
        let session = Session {
            id: new_id(),
            title: title.to_string(),
            workspace_id: workspace_id.map(str::to_string),
            pinned: false,
            context_summary: None,
            context_cutoff_seq: 0,
            worktree_path: None,
            worktree_branch: None,
            worktree_base: None,
            worktree_source: None,
            bot_id: bot_id.map(str::to_string),
            routine_id: routine_id.map(str::to_string),
            model_provider_id: None,
            model_id: None,
            created_at: now.clone(),
            updated_at: now,
        };
        let conn = self.conn();
        conn.execute(
            "INSERT INTO sessions(id, title, workspace_id, bot_id, routine_id, pinned, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                session.id,
                session.title,
                session.workspace_id,
                session.bot_id,
                session.routine_id,
                session.pinned as i64,
                session.created_at,
                session.updated_at
            ],
        )?;
        Ok(session)
    }

    fn session_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
        Ok(Session {
            id: row.get(0)?,
            title: row.get(1)?,
            workspace_id: row.get(2)?,
            pinned: row.get(3)?,
            context_summary: row.get(4)?,
            context_cutoff_seq: row.get(5)?,
            worktree_path: row.get(6)?,
            worktree_branch: row.get(7)?,
            worktree_base: row.get(8)?,
            worktree_source: row.get(9)?,
            bot_id: row.get(10)?,
            routine_id: row.get(11)?,
            model_provider_id: row.get(12)?,
            model_id: row.get(13)?,
            created_at: row.get(14)?,
            updated_at: row.get(15)?,
        })
    }

    pub fn list_sessions(&self) -> AppResult<Vec<Session>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, title, workspace_id, pinned, context_summary, context_cutoff_seq,
                    worktree_path, worktree_branch, worktree_base, worktree_source, bot_id, routine_id, model_provider_id, model_id, created_at, updated_at
             FROM sessions
             ORDER BY pinned DESC, updated_at DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([], Self::session_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_session(&self, id: &str) -> AppResult<Option<Session>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id, title, workspace_id, pinned, context_summary, context_cutoff_seq,
                        worktree_path, worktree_branch, worktree_base, worktree_source, bot_id, routine_id, model_provider_id, model_id, created_at, updated_at
                 FROM sessions WHERE id = ?1",
                params![id],
                Self::session_from_row,
            )
            .optional()?)
    }

    pub fn list_bot_sessions(&self, bot_id: &str, limit: u32) -> AppResult<Vec<Session>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, title, workspace_id, pinned, context_summary, context_cutoff_seq,
                    worktree_path, worktree_branch, worktree_base, worktree_source, bot_id, routine_id, model_provider_id, model_id, created_at, updated_at
             FROM sessions WHERE bot_id = ?1
             ORDER BY created_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![bot_id, limit], Self::session_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn latest_bot_chat_session(&self, bot_id: &str) -> AppResult<Option<Session>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id, title, workspace_id, pinned, context_summary, context_cutoff_seq,
                        worktree_path, worktree_branch, worktree_base, worktree_source, bot_id, routine_id, model_provider_id, model_id, created_at, updated_at
                 FROM sessions WHERE bot_id = ?1 AND routine_id IS NULL
                 ORDER BY updated_at DESC LIMIT 1",
                params![bot_id],
                Self::session_from_row,
            )
            .optional()?)
    }

    pub fn has_running_bot_task(&self, bot_id: &str) -> AppResult<bool> {
        let conn = self.conn();
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM tasks t JOIN sessions s ON t.session_id = s.id
                 WHERE s.bot_id = ?1 AND t.status IN (?2, ?3) LIMIT 1",
                params![bot_id, TASK_RUNNING, TASK_WAITING_APPROVAL],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn latest_assistant_text(&self, session_id: &str) -> AppResult<Option<String>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT content FROM messages WHERE session_id = ?1 AND role = 'assistant' AND TRIM(content) != '' ORDER BY seq DESC LIMIT 1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn set_session_model(
        &self,
        id: &str,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> AppResult<Session> {
        let changed = self.conn().execute(
            "UPDATE sessions SET model_provider_id = ?1, model_id = ?2, updated_at = ?3 WHERE id = ?4",
            params![provider_id, model_id, now_iso(), id],
        )?;
        if changed == 0 {
            return Err(AppError::msg("会话不存在"));
        }
        self.get_session(id)?
            .ok_or_else(|| AppError::msg("会话不存在"))
    }

    pub fn set_session_worktree(
        &self,
        id: &str,
        path: &str,
        branch: &str,
        base: Option<&str>,
        source: &str,
    ) -> AppResult<Session> {
        let now = now_iso();
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE sessions SET worktree_path = ?1, worktree_branch = ?2, worktree_base = ?3,
                        worktree_source = ?4, updated_at = ?5 WHERE id = ?6",
                params![path, branch, base, source, now, id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("会话不存在"));
            }
        }
        self.get_session(id)?
            .ok_or_else(|| AppError::msg("会话不存在"))
    }

    pub fn clear_session_worktree(&self, id: &str) -> AppResult<Session> {
        let now = now_iso();
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE sessions SET worktree_path = NULL, worktree_branch = NULL,
                        worktree_base = NULL, worktree_source = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("会话不存在"));
            }
        }
        self.get_session(id)?
            .ok_or_else(|| AppError::msg("会话不存在"))
    }

    pub fn workspace_worktree_session_count(&self, workspace_id: &str) -> AppResult<i64> {
        let conn = self.conn();
        let count = conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE workspace_id = ?1 AND worktree_path IS NOT NULL",
            params![workspace_id],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn delete_session_file_changes(&self, session_id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM task_file_changes WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    pub fn set_session_context(
        &self,
        id: &str,
        summary: &str,
        cutoff_seq: i64,
    ) -> AppResult<Session> {
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE sessions SET context_summary = ?1, context_cutoff_seq = ?2, updated_at = ?3 WHERE id = ?4",
                params![summary, cutoff_seq, now_iso(), id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("会话不存在"));
            }
        }
        self.get_session(id)?
            .ok_or_else(|| AppError::msg("会话不存在"))
    }

    pub fn set_session_pinned(&self, id: &str, pinned: bool) -> AppResult<Session> {
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE sessions SET pinned = ?1 WHERE id = ?2",
                params![pinned as i64, id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("会话不存在"));
            }
        }
        self.get_session(id)?
            .ok_or_else(|| AppError::msg("会话不存在"))
    }

    pub fn rename_session(&self, id: &str, title: &str) -> AppResult<Session> {
        let now = now_iso();
        {
            let conn = self.conn();
            let changed = conn.execute(
                "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
                params![title, now, id],
            )?;
            if changed == 0 {
                return Err(AppError::msg("会话不存在"));
            }
        }
        self.get_session(id)?
            .ok_or_else(|| AppError::msg("会话不存在"))
    }

    pub fn touch_session(&self, id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![now_iso(), id],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn history_stats(&self) -> AppResult<HistoryStats> {
        let conn = self.conn();
        let (count, bytes): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(
                length(CAST(content AS BLOB))
                + COALESCE(length(CAST(reasoning AS BLOB)), 0)
                + COALESCE(length(CAST(tool_calls AS BLOB)), 0)
                + COALESCE(length(CAST(attachments AS BLOB)), 0)
            ), 0) FROM messages",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let summary_bytes: i64 = conn.query_row(
            "SELECT COALESCE(SUM(length(CAST(context_summary AS BLOB))), 0) FROM sessions",
            [],
            |row| row.get(0),
        )?;
        Ok(HistoryStats {
            count,
            bytes: bytes + summary_bytes,
        })
    }

    pub fn has_running_task(&self) -> AppResult<bool> {
        let conn = self.conn();
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM tasks WHERE status IN (?1, ?2) LIMIT 1",
                params![TASK_RUNNING, TASK_WAITING_APPROVAL],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn clear_history(&self) -> AppResult<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM messages", [])?;
        tx.execute("DELETE FROM sessions", [])?;
        tx.execute("DELETE FROM audit_log", [])?;
        tx.execute("INSERT INTO messages_fts(messages_fts) VALUES('rebuild')", [])?;
        tx.commit()?;
        conn.execute_batch("VACUUM")?;
        Ok(())
    }

    // ---------- messages ----------

    fn message_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
        let tool_calls_raw: Option<String> = row.get(7)?;
        let tool_calls = tool_calls_raw.and_then(|raw| serde_json::from_str(&raw).ok());
        let attachments_raw: Option<String> = row.get(11)?;
        let attachments = attachments_raw
            .and_then(|raw| serde_json::from_str::<Vec<MessageAttachment>>(&raw).ok())
            .filter(|items| !items.is_empty());
        Ok(Message {
            seq: row.get(0)?,
            id: row.get(1)?,
            session_id: row.get(2)?,
            task_id: row.get(3)?,
            role: row.get(4)?,
            content: row.get(5)?,
            reasoning: row.get(6)?,
            tool_calls,
            tool_call_id: row.get(8)?,
            name: row.get(9)?,
            attachments,
            created_at: row.get(10)?,
        })
    }

    pub fn insert_message(&self, msg: NewMessage<'_>) -> AppResult<Message> {
        let conn = self.conn();
        let created_at = now_iso();
        let id = new_id();
        let tool_calls_raw = match msg.tool_calls {
            Some(value) => Some(serde_json::to_string(value)?),
            None => None,
        };
        let attachments = msg
            .attachments
            .filter(|items| !items.is_empty())
            .map(|items| items.to_vec());
        let attachments_raw = match &attachments {
            Some(items) => Some(serde_json::to_string(items)?),
            None => None,
        };
        conn.execute(
            "INSERT INTO messages(id, session_id, task_id, role, content, reasoning, tool_calls, tool_call_id, name, attachments, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                msg.session_id,
                msg.task_id,
                msg.role,
                msg.content,
                msg.reasoning,
                tool_calls_raw,
                msg.tool_call_id,
                msg.name,
                attachments_raw,
                created_at
            ],
        )?;
        let seq = conn.last_insert_rowid();
        Ok(Message {
            seq,
            id,
            session_id: msg.session_id.to_string(),
            task_id: msg.task_id.map(str::to_string),
            role: msg.role.to_string(),
            content: msg.content.to_string(),
            reasoning: msg.reasoning.map(str::to_string),
            tool_calls: msg.tool_calls.cloned(),
            tool_call_id: msg.tool_call_id.map(str::to_string),
            name: msg.name.map(str::to_string),
            attachments,
            created_at,
        })
    }

    pub fn list_messages(&self, session_id: &str) -> AppResult<Vec<Message>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT seq, id, session_id, task_id, role, content, reasoning, tool_calls, tool_call_id, name, created_at, attachments
             FROM messages WHERE session_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], Self::message_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_message(&self, id: &str) -> AppResult<Option<Message>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT seq, id, session_id, task_id, role, content, reasoning, tool_calls, tool_call_id, name, created_at, attachments
             FROM messages WHERE id = ?1",
            params![id],
            Self::message_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn update_user_message(
        &self,
        id: &str,
        content: &str,
        attachments: &[MessageAttachment],
    ) -> AppResult<()> {
        let attachments_raw = if attachments.is_empty() {
            None
        } else {
            Some(serde_json::to_string(attachments)?)
        };
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE messages SET content = ?1, attachments = ?2 WHERE id = ?3",
            params![content, attachments_raw, id],
        )?;
        if changed == 0 {
            return Err(AppError::msg("消息不存在"));
        }
        Ok(())
    }

    pub fn delete_messages_after(&self, session_id: &str, seq: i64) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM messages WHERE session_id = ?1 AND seq > ?2",
            params![session_id, seq],
        )?;
        Ok(())
    }

    pub fn reset_session_context(&self, session_id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE sessions SET context_summary = NULL, context_cutoff_seq = 0, updated_at = ?1 WHERE id = ?2",
            params![now_iso(), session_id],
        )?;
        Ok(())
    }

    pub fn task_ids_for_user_seq_at_or_after(
        &self,
        session_id: &str,
        seq: i64,
    ) -> AppResult<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id FROM tasks WHERE session_id = ?1 AND user_seq IS NOT NULL AND user_seq >= ?2",
        )?;
        let ids = stmt
            .query_map(params![session_id, seq], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }

    pub fn delete_tasks(&self, session_id: &str, task_ids: &[String]) -> AppResult<()> {
        if task_ids.is_empty() {
            return Ok(());
        }
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for task_id in task_ids {
            tx.execute(
                "DELETE FROM artifacts WHERE session_id = ?1 AND task_id = ?2",
                params![session_id, task_id],
            )?;
            tx.execute(
                "DELETE FROM audit_log WHERE session_id = ?1 AND task_id = ?2",
                params![session_id, task_id],
            )?;
            tx.execute(
                "DELETE FROM tasks WHERE session_id = ?1 AND id = ?2",
                params![session_id, task_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Copies messages (and their tasks, steps, todos, artifacts) up to `up_to_seq`
    /// from `source_session_id` into `new_session_id`.
    pub fn branch_session_copy(
        &self,
        source_session_id: &str,
        new_session_id: &str,
        up_to_seq: i64,
    ) -> AppResult<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let mut stmt = tx.prepare(
            "SELECT seq, id, session_id, task_id, role, content, reasoning, tool_calls, tool_call_id, name, created_at, attachments
             FROM messages WHERE session_id = ?1 AND seq <= ?2 ORDER BY seq ASC",
        )?;
        let source_messages = stmt
            .query_map(params![source_session_id, up_to_seq], Self::message_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);

        let mut task_map: HashMap<String, String> = HashMap::new();
        for message in &source_messages {
            if let Some(task_id) = &message.task_id
                && !task_map.contains_key(task_id)
            {
                task_map.insert(task_id.clone(), new_id());
            }
        }
        let mut seq_map: HashMap<i64, i64> = HashMap::new();
        for message in &source_messages {
            let tool_calls_raw = match &message.tool_calls {
                Some(value) => Some(serde_json::to_string(value)?),
                None => None,
            };
            let attachments_raw = match &message.attachments {
                Some(items) if !items.is_empty() => Some(serde_json::to_string(items)?),
                _ => None,
            };
            let mapped_task = message
                .task_id
                .as_ref()
                .and_then(|id| task_map.get(id))
                .cloned();
            tx.execute(
                "INSERT INTO messages(id, session_id, task_id, role, content, reasoning, tool_calls, tool_call_id, name, attachments, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    new_id(),
                    new_session_id,
                    mapped_task,
                    message.role,
                    message.content,
                    message.reasoning,
                    tool_calls_raw,
                    message.tool_call_id,
                    message.name,
                    attachments_raw,
                    message.created_at
                ],
            )?;
            seq_map.insert(message.seq, tx.last_insert_rowid());
        }

        for (old_task_id, new_task_id) in &task_map {
            let row = tx
                .query_row(
                    "SELECT title, status, error, model, input_tokens, output_tokens, cached_tokens, reasoning_tokens, generation_ms, first_token_ms, created_at, finished_at, user_seq
                     FROM tasks WHERE id = ?1 AND session_id = ?2",
                    params![old_task_id, source_session_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, i64>(4)?,
                            row.get::<_, i64>(5)?,
                            row.get::<_, i64>(6)?,
                            row.get::<_, i64>(7)?,
                            row.get::<_, i64>(8)?,
                            row.get::<_, i64>(9)?,
                            row.get::<_, String>(10)?,
                            row.get::<_, Option<String>>(11)?,
                            row.get::<_, Option<i64>>(12)?,
                        ))
                    },
                )
                .optional()?;
            let Some((
                title,
                status,
                error,
                model,
                input_tokens,
                output_tokens,
                cached_tokens,
                reasoning_tokens,
                generation_ms,
                first_token_ms,
                created_at,
                finished_at,
                user_seq,
            )) = row
            else {
                continue;
            };
            let mapped_user_seq = user_seq.and_then(|seq| seq_map.get(&seq).copied());
            tx.execute(
                "INSERT INTO tasks(id, session_id, title, status, error, model, input_tokens, output_tokens, cached_tokens, reasoning_tokens, generation_ms, first_token_ms, created_at, finished_at, user_seq)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    new_task_id,
                    new_session_id,
                    title,
                    status,
                    error,
                    model,
                    input_tokens,
                    output_tokens,
                    cached_tokens,
                    reasoning_tokens,
                    generation_ms,
                    first_token_ms,
                    created_at,
                    finished_at,
                    mapped_user_seq
                ],
            )?;
            let mut step_stmt = tx.prepare(
                "SELECT id, task_id, session_id, kind, name, status, detail, output, created_at
                 FROM task_steps WHERE task_id = ?1 ORDER BY seq ASC",
            )?;
            let steps = step_stmt
                .query_map(params![old_task_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, String>(8)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(step_stmt);
            for (_, _, _, kind, name, status, detail, output, created_at) in steps {
                tx.execute(
                    "INSERT INTO task_steps(id, task_id, session_id, kind, name, status, detail, output, created_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        new_id(),
                        new_task_id,
                        new_session_id,
                        kind,
                        name,
                        status,
                        detail,
                        output,
                        created_at
                    ],
                )?;
            }
            let mut todo_stmt = tx.prepare(
                "SELECT id, content, status, position, updated_at
                 FROM task_todos WHERE task_id = ?1 ORDER BY position ASC",
            )?;
            let todos = todo_stmt
                .query_map(params![old_task_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(todo_stmt);
            for (id, content, status, position, updated_at) in todos {
                tx.execute(
                    "INSERT INTO task_todos(task_id, id, content, status, position, updated_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                    params![new_task_id, id, content, status, position, updated_at],
                )?;
            }
            let mut artifact_stmt = tx.prepare(
                "SELECT name, path, relative_path, size, mime, created_at
                 FROM artifacts WHERE task_id = ?1 AND session_id = ?2",
            )?;
            let artifacts = artifact_stmt
                .query_map(params![old_task_id, source_session_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(artifact_stmt);
            for (name, path, relative_path, size, mime, created_at) in artifacts {
                tx.execute(
                    "INSERT OR IGNORE INTO artifacts(id, session_id, task_id, name, path, relative_path, size, mime, created_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        new_id(),
                        new_session_id,
                        new_task_id,
                        name,
                        path,
                        relative_path,
                        size,
                        mime,
                        created_at
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn snippet_around(content: &str, query: &str, max_chars: usize) -> String {
        let chars: Vec<char> = content.chars().collect();
        if chars.len() <= max_chars {
            return content.to_string();
        }
        let lower: Vec<char> = content.to_lowercase().chars().collect();
        let needle: Vec<char> = query.to_lowercase().chars().collect();
        let hit = (!needle.is_empty() && lower.len() == chars.len())
            .then(|| {
                lower
                    .windows(needle.len())
                    .position(|window| window == needle.as_slice())
            })
            .flatten();
        let start = match hit {
            Some(index) => index.saturating_sub(16).min(chars.len() - max_chars),
            None => 0,
        };
        let end = start + max_chars;
        let mut out = String::new();
        if start > 0 {
            out.push('…');
        }
        out.extend(&chars[start..end]);
        if end < chars.len() {
            out.push('…');
        }
        out
    }

    pub fn search_messages(&self, query: &str, limit: u32) -> AppResult<Vec<SearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 50) as i64;
        let conn = self.conn();
        let mut out = Vec::new();
        if q.chars().count() >= 3 {
            let match_query = format!("\"{}\"", q.replace('"', " "));
            let mut stmt = conn.prepare(
                "SELECT m.session_id, s.title, m.id,
                        snippet(messages_fts, 0, '', '', '…', 16),
                        m.created_at
                 FROM messages_fts
                 JOIN messages m ON m.seq = messages_fts.rowid
                 JOIN sessions s ON s.id = m.session_id
                 WHERE messages_fts MATCH ?1 AND m.content <> ''
                 ORDER BY rank LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![match_query, limit], |row| {
                Ok(SearchHit {
                    session_id: row.get(0)?,
                    session_title: row.get(1)?,
                    message_id: row.get(2)?,
                    snippet: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let escaped = q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let pattern = format!("%{escaped}%");
            let mut stmt = conn.prepare(
                "SELECT m.session_id, s.title, m.id, m.content, m.created_at
                 FROM messages m JOIN sessions s ON s.id = m.session_id
                 WHERE m.content LIKE ?1 ESCAPE '\\' AND m.content <> ''
                 ORDER BY m.seq DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![pattern, limit], |row| {
                let content: String = row.get(3)?;
                Ok(SearchHit {
                    session_id: row.get(0)?,
                    session_title: row.get(1)?,
                    message_id: row.get(2)?,
                    snippet: Self::snippet_around(&content, q, 80),
                    created_at: row.get(4)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Searches user/assistant messages across all sessions for the agent's session_search tool.
    pub fn search_session_history(
        &self,
        query: &str,
        limit: u32,
    ) -> AppResult<Vec<SessionSearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 20) as i64;
        let terms: Vec<String> = q
            .split_whitespace()
            .map(str::trim)
            .filter(|term| !term.is_empty())
            .map(str::to_string)
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        let mut out = Vec::new();
        if terms.iter().all(|term| term.chars().count() >= 3) {
            let match_query = terms
                .iter()
                .map(|term| format!("\"{}\"", term.replace('"', " ")))
                .collect::<Vec<_>>()
                .join(" ");
            let mut stmt = conn.prepare(
                "SELECT m.session_id, s.title, m.id, m.role,
                        snippet(messages_fts, 0, '', '', '…', 16),
                        m.created_at
                 FROM messages_fts
                 JOIN messages m ON m.seq = messages_fts.rowid
                 JOIN sessions s ON s.id = m.session_id
                 WHERE messages_fts MATCH ?1 AND m.content <> ''
                   AND m.role IN ('user', 'assistant')
                 ORDER BY rank LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![match_query, limit], |row| {
                Ok(SessionSearchHit {
                    session_id: row.get(0)?,
                    session_title: row.get(1)?,
                    message_id: row.get(2)?,
                    role: row.get(3)?,
                    snippet: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut clauses = vec![
                "m.content <> ''".to_string(),
                "m.role IN ('user', 'assistant')".to_string(),
            ];
            let mut values: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Integer(limit)];
            for term in &terms {
                let escaped = term
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_");
                values.push(rusqlite::types::Value::Text(format!("%{escaped}%")));
                clauses.push(format!("m.content LIKE ?{} ESCAPE '\\'", values.len()));
            }
            let sql = format!(
                "SELECT m.session_id, s.title, m.id, m.role, m.content, m.created_at
                 FROM messages m JOIN sessions s ON s.id = m.session_id
                 WHERE {} ORDER BY m.seq DESC LIMIT ?1",
                clauses.join(" AND ")
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(values), |row| {
                let content: String = row.get(4)?;
                Ok(SessionSearchHit {
                    session_id: row.get(0)?,
                    session_title: row.get(1)?,
                    message_id: row.get(2)?,
                    role: row.get(3)?,
                    snippet: Self::snippet_around(&content, q, 120),
                    created_at: row.get(5)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    // ---------- tasks & steps ----------

    pub fn create_task(&self, session_id: &str, title: &str) -> AppResult<Task> {
        self.create_task_with_user_seq(session_id, title, None)
    }

    pub fn create_task_for_message(
        &self,
        session_id: &str,
        title: &str,
        user_seq: i64,
    ) -> AppResult<Task> {
        self.create_task_with_user_seq(session_id, title, Some(user_seq))
    }

    fn create_task_with_user_seq(
        &self,
        session_id: &str,
        title: &str,
        user_seq: Option<i64>,
    ) -> AppResult<Task> {
        let task = Task {
            id: new_id(),
            session_id: session_id.to_string(),
            title: title.to_string(),
            status: TASK_RUNNING.to_string(),
            error: None,
            model: None,
            input_tokens: 0,
            output_tokens: 0,
            cached_tokens: 0,
            reasoning_tokens: 0,
            generation_ms: 0,
            first_token_ms: 0,
            created_at: now_iso(),
            finished_at: None,
            steps: Vec::new(),
            file_changes: Vec::new(),
            todos: Vec::new(),
        };
        let conn = self.conn();
        conn.execute(
            "INSERT INTO tasks(id, session_id, title, status, error, created_at, finished_at, user_seq)
             VALUES(?1, ?2, ?3, ?4, NULL, ?5, NULL, ?6)",
            params![
                task.id,
                task.session_id,
                task.title,
                task.status,
                task.created_at,
                user_seq
            ],
        )?;
        Ok(task)
    }

    fn steps_for_task(conn: &Connection, task_id: &str) -> AppResult<Vec<TaskStep>> {
        let mut stmt = conn.prepare(
            "SELECT seq, id, task_id, session_id, kind, name, status, detail, output, created_at
             FROM task_steps WHERE task_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![task_id], |row| {
            let detail_raw: Option<String> = row.get(7)?;
            Ok(TaskStep {
                seq: row.get(0)?,
                id: row.get(1)?,
                task_id: row.get(2)?,
                session_id: row.get(3)?,
                kind: row.get(4)?,
                name: row.get(5)?,
                status: row.get(6)?,
                detail: detail_raw.and_then(|raw| serde_json::from_str(&raw).ok()),
                output: row.get(8)?,
                created_at: row.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn todos_for_task(conn: &Connection, task_id: &str) -> AppResult<Vec<Todo>> {
        let mut stmt = conn.prepare(
            "SELECT id, content, status FROM task_todos WHERE task_id = ?1 ORDER BY position ASC",
        )?;
        let rows = stmt.query_map(params![task_id], |row| {
            Ok(Todo {
                id: row.get(0)?,
                content: row.get(1)?,
                status: row.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn set_task_todos(&self, task_id: &str, todos: &[Todo]) -> AppResult<Vec<Todo>> {
        let conn = self.conn();
        conn.execute("DELETE FROM task_todos WHERE task_id = ?1", params![task_id])?;
        let now = now_iso();
        for (position, todo) in todos.iter().enumerate() {
            conn.execute(
                "INSERT INTO task_todos(task_id, id, content, status, position, updated_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    task_id,
                    todo.id,
                    todo.content,
                    todo.status,
                    position as i64,
                    now
                ],
            )?;
        }
        Self::todos_for_task(&conn, task_id)
    }

    pub fn list_task_todos(&self, task_id: &str) -> AppResult<Vec<Todo>> {
        let conn = self.conn();
        Self::todos_for_task(&conn, task_id)
    }

    fn task_by_id(conn: &Connection, id: &str) -> AppResult<Option<Task>> {
        let task = conn
            .query_row(
                "SELECT id, session_id, title, status, error, model, input_tokens, output_tokens, cached_tokens, reasoning_tokens, generation_ms, first_token_ms, created_at, finished_at
                 FROM tasks WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Task {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        title: row.get(2)?,
                        status: row.get(3)?,
                        error: row.get(4)?,
                        model: row.get(5)?,
                        input_tokens: row.get(6)?,
                        output_tokens: row.get(7)?,
                        cached_tokens: row.get(8)?,
                        reasoning_tokens: row.get(9)?,
                        generation_ms: row.get(10)?,
                        first_token_ms: row.get(11)?,
                        created_at: row.get(12)?,
                        finished_at: row.get(13)?,
                        steps: Vec::new(),
                        file_changes: Vec::new(),
                        todos: Vec::new(),
                    })
                },
            )
            .optional()?;
        match task {
            Some(mut task) => {
                task.steps = Self::steps_for_task(conn, &task.id)?;
                task.file_changes = Self::file_changes_for_task(conn, &task.id)?;
                task.todos = Self::todos_for_task(conn, &task.id)?;
                Ok(Some(task))
            }
            None => Ok(None),
        }
    }

    pub fn get_task(&self, id: &str) -> AppResult<Option<Task>> {
        let conn = self.conn();
        Self::task_by_id(&conn, id)
    }

    pub fn list_tasks(&self, session_id: &str) -> AppResult<Vec<Task>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id FROM tasks WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let ids: Vec<String> = stmt
            .query_map(params![session_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for id in ids {
            if let Some(task) = Self::task_by_id(&conn, &id)? {
                out.push(task);
            }
        }
        Ok(out)
    }

    pub fn running_task_id(&self, session_id: &str) -> AppResult<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id FROM tasks WHERE session_id = ?1 AND status IN (?2, ?3) LIMIT 1",
                params![session_id, TASK_RUNNING, TASK_WAITING_APPROVAL],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn upsert_file_change(
        &self,
        task_id: &str,
        session_id: &str,
        path: &str,
        added: u32,
        removed: u32,
        deleted: bool,
        baseline_exists: bool,
        snapshot_path: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO task_file_changes(task_id, session_id, path, added, removed, baseline_exists, snapshot_path, deleted, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
             ON CONFLICT(task_id, path) DO UPDATE SET
                added = excluded.added,
                removed = excluded.removed,
                baseline_exists = excluded.baseline_exists,
                snapshot_path = excluded.snapshot_path,
                deleted = excluded.deleted,
                updated_at = excluded.updated_at",
            params![
                task_id,
                session_id,
                path,
                added,
                removed,
                i64::from(baseline_exists),
                snapshot_path,
                i64::from(deleted),
                now_iso()
            ],
        )?;
        Ok(())
    }

    fn file_change_record_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<FileChangeRecord> {
        Ok(FileChangeRecord {
            path: row.get(0)?,
            added: row.get::<_, i64>(1)?.max(0) as u32,
            removed: row.get::<_, i64>(2)?.max(0) as u32,
            deleted: row.get::<_, i64>(3)? != 0,
            baseline_exists: row.get::<_, i64>(4)? != 0,
            snapshot_path: row.get(5)?,
        })
    }

    fn file_change_records_for_task(
        conn: &Connection,
        task_id: &str,
    ) -> AppResult<Vec<FileChangeRecord>> {
        let mut stmt = conn.prepare(
            "SELECT path, added, removed, deleted, baseline_exists, snapshot_path
             FROM task_file_changes WHERE task_id = ?1 ORDER BY path ASC",
        )?;
        let rows = stmt
            .query_map(params![task_id], Self::file_change_record_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    fn file_changes_for_task(conn: &Connection, task_id: &str) -> AppResult<Vec<FileChange>> {
        Ok(Self::file_change_records_for_task(conn, task_id)?
            .iter()
            .map(FileChangeRecord::to_change)
            .collect())
    }

    pub fn file_change_records(&self, task_id: &str) -> AppResult<Vec<FileChangeRecord>> {
        let conn = self.conn();
        Self::file_change_records_for_task(&conn, task_id)
    }

    pub fn delete_file_change(&self, task_id: &str, path: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM task_file_changes WHERE task_id = ?1 AND path = ?2",
            params![task_id, path],
        )?;
        Ok(())
    }

    pub fn latest_task_id(&self, session_id: &str) -> AppResult<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id FROM tasks WHERE session_id = ?1
                 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn task_ids_for_session(&self, session_id: &str) -> AppResult<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM tasks WHERE session_id = ?1")?;
        let ids = stmt
            .query_map(params![session_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }

    /// Returns `(task_id, latest change time)` for every task that recorded file changes,
    /// newest first.
    pub fn file_change_task_activity(&self) -> AppResult<Vec<(String, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT task_id, MAX(updated_at) AS latest FROM task_file_changes
             GROUP BY task_id ORDER BY latest DESC",
        )?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn mark_task_snapshot_skipped(&self, task_id: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE task_file_changes SET snapshot_path = 'skipped'
             WHERE task_id = ?1 AND (snapshot_path IS NULL OR snapshot_path <> 'skipped')",
            params![task_id],
        )?;
        Ok(())
    }

    /// Returns the changed files of the latest task in this session.
    pub fn latest_file_changes(&self, session_id: &str) -> AppResult<Vec<FileChange>> {
        let Some(task_id) = self.latest_task_id(session_id)? else {
            return Ok(Vec::new());
        };
        let conn = self.conn();
        Self::file_changes_for_task(&conn, &task_id)
    }

    pub fn set_task_status(&self, id: &str, status: &str, error: Option<&str>) -> AppResult<Task> {
        let terminal = matches!(status, TASK_COMPLETED | TASK_FAILED | TASK_CANCELLED);
        {
            let conn = self.conn();
            if terminal {
                conn.execute(
                    "UPDATE tasks SET status = ?1, error = ?2, finished_at = ?3 WHERE id = ?4",
                    params![status, error, now_iso(), id],
                )?;
            } else {
                conn.execute(
                    "UPDATE tasks SET status = ?1, error = ?2, finished_at = NULL WHERE id = ?3",
                    params![status, error, id],
                )?;
            }
        }
        self.get_task(id)?
            .ok_or_else(|| AppError::msg("任务不存在"))
    }

    pub fn set_task_model(&self, id: &str, model: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE tasks SET model = ?1 WHERE id = ?2",
            params![model, id],
        )?;
        Ok(())
    }

    pub fn set_task_usage(
        &self,
        id: &str,
        input_tokens: i64,
        output_tokens: i64,
        cached_tokens: i64,
        reasoning_tokens: i64,
        generation_ms: i64,
        first_token_ms: i64,
    ) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE tasks SET input_tokens = ?1, output_tokens = ?2, cached_tokens = ?3, reasoning_tokens = ?4, generation_ms = ?5, first_token_ms = ?6 WHERE id = ?7",
            params![
                input_tokens,
                output_tokens,
                cached_tokens,
                reasoning_tokens,
                generation_ms,
                first_token_ms,
                id
            ],
        )?;
        Ok(())
    }

    pub fn recover_interrupted_tasks(&self) -> AppResult<usize> {
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE tasks SET status = ?1, error = ?2, finished_at = ?3
             WHERE status IN (?4, ?5)",
            params![
                TASK_INTERRUPTED,
                "应用在任务执行期间退出，任务已中断，可点击“继续运行”恢复。",
                now_iso(),
                TASK_RUNNING,
                TASK_WAITING_APPROVAL
            ],
        )?;
        conn.execute(
            "UPDATE task_steps SET status = 'failed', output = COALESCE(output, '执行被中断')
             WHERE status IN ('running', ?1)",
            params![TASK_WAITING_APPROVAL],
        )?;
        Ok(changed)
    }

    pub fn add_step(&self, step: NewStep<'_>) -> AppResult<TaskStep> {
        let conn = self.conn();
        let created_at = now_iso();
        let id = new_id();
        let detail_raw = match step.detail {
            Some(value) => Some(serde_json::to_string(value)?),
            None => None,
        };
        conn.execute(
            "INSERT INTO task_steps(id, task_id, session_id, kind, name, status, detail, output, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                step.task_id,
                step.session_id,
                step.kind,
                step.name,
                step.status,
                detail_raw,
                step.output,
                created_at
            ],
        )?;
        let seq = conn.last_insert_rowid();
        Ok(TaskStep {
            seq,
            id,
            task_id: step.task_id.to_string(),
            session_id: step.session_id.to_string(),
            kind: step.kind.to_string(),
            name: step.name.to_string(),
            status: step.status.to_string(),
            detail: step.detail.cloned(),
            output: step.output.map(str::to_string),
            created_at,
        })
    }

    pub fn set_step_status(&self, id: &str, status: &str, output: Option<&str>) -> AppResult<()> {
        let conn = self.conn();
        match output {
            Some(output) => {
                conn.execute(
                    "UPDATE task_steps SET status = ?1, output = ?2 WHERE id = ?3",
                    params![status, output, id],
                )?;
            }
            None => {
                conn.execute(
                    "UPDATE task_steps SET status = ?1 WHERE id = ?2",
                    params![status, id],
                )?;
            }
        }
        Ok(())
    }

    // ---------- artifacts ----------

    fn artifact_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Artifact> {
        Ok(Artifact {
            id: row.get(0)?,
            session_id: row.get(1)?,
            task_id: row.get(2)?,
            name: row.get(3)?,
            path: row.get(4)?,
            relative_path: row.get(5)?,
            size: row.get(6)?,
            mime: row.get(7)?,
            created_at: row.get(8)?,
        })
    }

    pub fn upsert_artifact(&self, artifact: NewArtifact<'_>) -> AppResult<Artifact> {
        let now = now_iso();
        let id = {
            let conn = self.conn();
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM artifacts WHERE session_id = ?1 AND path = ?2",
                    params![artifact.session_id, artifact.path],
                    |row| row.get(0),
                )
                .optional()?;
            match existing {
                Some(id) => {
                    conn.execute(
                        "UPDATE artifacts SET task_id = ?1, name = ?2, relative_path = ?3, size = ?4,
                                mime = ?5, created_at = ?6 WHERE id = ?7",
                        params![
                            artifact.task_id,
                            artifact.name,
                            artifact.relative_path,
                            artifact.size,
                            artifact.mime,
                            now,
                            id
                        ],
                    )?;
                    id
                }
                None => {
                    let id = new_id();
                    conn.execute(
                        "INSERT INTO artifacts(id, session_id, task_id, name, path, relative_path, size, mime, created_at)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            id,
                            artifact.session_id,
                            artifact.task_id,
                            artifact.name,
                            artifact.path,
                            artifact.relative_path,
                            artifact.size,
                            artifact.mime,
                            now
                        ],
                    )?;
                    id
                }
            }
        };
        self.get_artifact(&id)?
            .ok_or_else(|| AppError::msg("产物记录失败"))
    }

    pub fn get_artifact(&self, id: &str) -> AppResult<Option<Artifact>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT id, session_id, task_id, name, path, relative_path, size, mime, created_at
                 FROM artifacts WHERE id = ?1",
                params![id],
                Self::artifact_from_row,
            )
            .optional()?)
    }

    pub fn list_artifacts(&self, session_id: &str) -> AppResult<Vec<Artifact>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, task_id, name, path, relative_path, size, mime, created_at
             FROM artifacts WHERE session_id = ?1 ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map(params![session_id], Self::artifact_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // ---------- audit ----------

    pub fn insert_audit(&self, audit: NewAudit<'_>) -> AppResult<String> {
        let id = new_id();
        let conn = self.conn();
        conn.execute(
            "INSERT INTO audit_log(id, session_id, task_id, tool, command, cwd, decision, rule_source, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                audit.session_id,
                audit.task_id,
                audit.tool,
                audit.command,
                audit.cwd,
                audit.decision,
                audit.rule_source,
                now_iso()
            ],
        )?;
        Ok(id)
    }

    pub fn update_audit_result(
        &self,
        id: &str,
        exit_code: Option<i64>,
        duration_ms: i64,
        output_preview: &str,
    ) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE audit_log SET exit_code = ?1, duration_ms = ?2, output_preview = ?3 WHERE id = ?4",
            params![exit_code, duration_ms, output_preview, id],
        )?;
        Ok(())
    }

    pub fn list_audit(&self, session_id: &str, limit: u32) -> AppResult<Vec<AuditEntry>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT seq, id, session_id, task_id, tool, command, cwd, decision, rule_source, exit_code,
                    duration_ms, output_preview, created_at
             FROM audit_log WHERE session_id = ?1 ORDER BY seq DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, limit.clamp(1, 200) as i64], |row| {
            Ok(AuditEntry {
                seq: row.get(0)?,
                id: row.get(1)?,
                session_id: row.get(2)?,
                task_id: row.get(3)?,
                tool: row.get(4)?,
                command: row.get(5)?,
                cwd: row.get(6)?,
                decision: row.get(7)?,
                rule_source: row.get(8)?,
                exit_code: row.get(9)?,
                duration_ms: row.get(10)?,
                output_preview: row.get(11)?,
                created_at: row.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bot_input(workspace_id: Option<&str>) -> BotInput {
        BotInput {
            id: None,
            name: "小图".to_string(),
            title: "视觉设计师".to_string(),
            icon: Some("palette".to_string()),
            color: Some("#d9589a".to_string()),
            persona: "把想法变成海报".to_string(),
            workspace_id: workspace_id.map(str::to_string),
            abilities: BotAbilities {
                image: true,
                web: true,
                skills: vec!["skill-a".to_string()],
                ..Default::default()
            },
            models: vec![ModelRef {
                provider_id: "provider-1".to_string(),
                model_id: "model-a".to_string(),
            }],
            default_model: Some(ModelRef {
                provider_id: "provider-1".to_string(),
                model_id: "model-a".to_string(),
            }),
            image_model: None,
            video_model: None,
            enabled: true,
            routines: vec![BotRoutineInput {
                id: None,
                name: "每日海报".to_string(),
                prompt: "生成 3 张海报".to_string(),
                schedule_kind: "daily".to_string(),
                schedule_value: "09:00".to_string(),
                timezone: "Asia/Shanghai".to_string(),
                expires_at: None,
                enabled: true,
            }],
        }
    }

    #[test]
    fn bots_and_routines_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let input = sample_bot_input(Some("ws-1"));
        let next = vec!["2026-12-25T01:00:00.000Z".to_string()];
        let bot = db.save_bot(&input, &next).unwrap();
        assert_eq!(bot.name, "小图");
        assert_eq!(bot.icon, "palette");
        assert!(bot.abilities.image && bot.abilities.web);
        assert_eq!(bot.abilities.skills, vec!["skill-a"]);
        assert_eq!(bot.models.len(), 1);
        assert_eq!(
            bot.default_model.as_ref().map(|model| model.model_id.as_str()),
            Some("model-a")
        );
        let routines = db.list_bot_routines(&bot.id).unwrap();
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].next_run_at, "2026-12-25T01:00:00.000Z");
        assert_eq!(db.due_bot_routines("2026-12-24T00:00:00.000Z").unwrap().len(), 0);
        let due = db.due_bot_routines("2026-12-26T00:00:00.000Z").unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].0.id, bot.id);

        let routine_id = routines[0].id.clone();
        let sessions = db
            .create_bot_session("小图 · 每日海报", Some("ws-1"), &bot.id, Some(&routine_id))
            .unwrap();
        assert_eq!(sessions.bot_id.as_deref(), Some(bot.id.as_str()));
        assert_eq!(db.list_bot_sessions(&bot.id, 10).unwrap().len(), 1);
        assert!(db.latest_bot_chat_session(&bot.id).unwrap().is_none());
        db.create_bot_session("小图 · 对话", Some("ws-1"), &bot.id, None)
            .unwrap();
        assert!(db.latest_bot_chat_session(&bot.id).unwrap().is_some());

        // Editing with the routine kept preserves it; removing it deletes the row.
        let mut edit = sample_bot_input(Some("ws-1"));
        edit.id = Some(bot.id.clone());
        edit.routines[0].id = Some(routine_id.clone());
        let updated = db.save_bot(&edit, &next).unwrap();
        assert_eq!(updated.title, "视觉设计师");
        assert_eq!(db.list_bot_routines(&bot.id).unwrap().len(), 1);

        edit.routines.clear();
        db.save_bot(&edit, &[]).unwrap();
        assert!(db.list_bot_routines(&bot.id).unwrap().is_empty());

        assert!(db.set_bot_routine_enabled(&routine_id, false, None).is_err());
        db.delete_bot(&bot.id).unwrap();
        assert!(db.get_bot(&bot.id).unwrap().is_none());
    }

    #[test]
    fn legacy_automations_migrate_into_bots() {
        let dir = std::env::temp_dir().join(format!("openwork-db-migrate-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("openwork.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE automations (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    prompt TEXT NOT NULL,
                    workspace_id TEXT,
                    schedule_kind TEXT NOT NULL,
                    schedule_value TEXT NOT NULL,
                    timezone TEXT NOT NULL,
                    expires_at TEXT,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    next_run_at TEXT NOT NULL,
                    last_run_at TEXT,
                    last_status TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                INSERT INTO automations VALUES(
                    'a1','每日简报','整理行业新闻',NULL,'daily','09:00','Asia/Shanghai',NULL,0,
                    '2026-12-25T01:00:00.000Z',NULL,NULL,'2026-12-20T00:00:00.000Z','2026-12-20T00:00:00.000Z'
                );",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let bots = db.list_bots().unwrap();
        assert_eq!(bots.len(), 1);
        assert_eq!(bots[0].name, "每日简报");
        assert!(!bots[0].enabled);
        let routines = db.list_bot_routines(&bots[0].id).unwrap();
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].name, "定时任务");
        assert_eq!(routines[0].prompt, "整理行业新闻");
        assert_eq!(routines[0].schedule_value, "09:00");
        assert_eq!(routines[0].next_run_at, "2026-12-25T01:00:00.000Z");

        // Reopening does not migrate twice.
        let reopened = Db::open(&path).unwrap();
        assert_eq!(reopened.list_bots().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_message_and_search_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("新对话", Some("ws-1")).unwrap();
        db.insert_message(NewMessage {
            session_id: &session.id,
            task_id: None,
            role: "user",
            content: "帮我整理本周的项目进度周报",
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
        })
        .unwrap();
        let messages = db.list_messages(&session.id).unwrap();
        assert_eq!(messages.len(), 1);

        let hits = db.search_messages("项目进度", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, session.id);

        let short_hits = db.search_messages("周报", 10).unwrap();
        assert_eq!(short_hits.len(), 1);

        let updated = db
            .set_session_context(&session.id, "此前对话摘要", messages[0].seq)
            .unwrap();
        assert_eq!(updated.context_summary.as_deref(), Some("此前对话摘要"));
        assert_eq!(updated.context_cutoff_seq, messages[0].seq);
        let reloaded = db.get_session(&session.id).unwrap().unwrap();
        assert_eq!(reloaded.context_summary.as_deref(), Some("此前对话摘要"));
        assert_eq!(reloaded.context_cutoff_seq, messages[0].seq);
    }

    #[test]
    fn deleting_session_cascades_and_clears_fts() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("测试", Some("ws-1")).unwrap();
        db.insert_message(NewMessage {
            session_id: &session.id,
            task_id: None,
            role: "user",
            content: "alpha beta gamma delta",
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
        })
        .unwrap();
        assert_eq!(db.search_messages("beta", 10).unwrap().len(), 1);
        db.delete_session(&session.id).unwrap();
        assert!(db.search_messages("beta", 10).unwrap().is_empty());
    }

    #[test]
    fn history_stats_and_clear_remove_all_sessions_and_messages() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("测试", Some("ws-1")).unwrap();
        let task = db.create_task(&session.id, "任务").unwrap();
        db.insert_message(NewMessage {
            session_id: &session.id,
            task_id: Some(&task.id),
            role: "user",
            content: "alpha beta gamma",
            reasoning: Some("thinking"),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
        })
        .unwrap();
        db.insert_message(NewMessage {
            session_id: &session.id,
            task_id: Some(&task.id),
            role: "assistant",
            content: "delta epsilon",
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
            name: None,
            attachments: None,
        })
        .unwrap();
        db.set_session_context(&session.id, "摘要", 2).unwrap();
        assert!(db.has_running_task().unwrap());
        let stats = db.history_stats().unwrap();
        assert_eq!(stats.count, 2);
        let expected = ("alpha beta gamma".len()
            + "thinking".len()
            + "delta epsilon".len()
            + "摘要".len()) as i64;
        assert_eq!(stats.bytes, expected);

        db.clear_history().unwrap();
        assert_eq!(
            db.history_stats().unwrap(),
            HistoryStats { count: 0, bytes: 0 }
        );
        assert!(db.list_sessions().unwrap().is_empty());
        assert!(db.list_tasks(&session.id).unwrap().is_empty());
        assert!(db.search_messages("beta", 10).unwrap().is_empty());
        assert!(!db.has_running_task().unwrap());
    }

    #[test]
    fn interrupted_tasks_are_marked_failed() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("新对话", Some("ws-1")).unwrap();
        let task = db.create_task(&session.id, "写周报").unwrap();
        let step = db
            .add_step(NewStep {
                task_id: &task.id,
                session_id: &session.id,
                kind: "tool",
                name: "terminal_run",
                status: TASK_WAITING_APPROVAL,
                detail: None,
                output: None,
            })
            .unwrap();
        assert_eq!(db.recover_interrupted_tasks().unwrap(), 1);
        let recovered = db.get_task(&task.id).unwrap().unwrap();
        assert_eq!(recovered.status, TASK_INTERRUPTED);
        assert!(recovered.error.unwrap().contains("中断"));
        assert_eq!(recovered.steps[0].id, step.id);
        assert_eq!(recovered.steps[0].status, "failed");
    }

    #[test]
    fn task_steps_and_artifacts_update() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("新对话", Some("ws-1")).unwrap();
        let task = db.create_task(&session.id, "测试任务").unwrap();
        let step = db
            .add_step(NewStep {
                task_id: &task.id,
                session_id: &session.id,
                kind: "tool",
                name: "file_write",
                status: "running",
                detail: Some(&serde_json::json!({"path": "a.txt"})),
                output: None,
            })
            .unwrap();
        db.set_step_status(&step.id, "completed", Some("已写入"))
            .unwrap();
        db.set_task_model(&task.id, "测试模型").unwrap();
        db.set_task_usage(&task.id, 300, 120, 200, 40, 1000, 120).unwrap();
        assert!(db.running_task_id(&session.id).unwrap().as_deref() == Some(task.id.as_str()));
        let updated = db.set_task_status(&task.id, TASK_COMPLETED, None).unwrap();
        assert_eq!(updated.steps.len(), 1);
        assert_eq!(updated.steps[0].status, "completed");
        assert_eq!(updated.model.as_deref(), Some("测试模型"));
        assert_eq!(updated.input_tokens, 300);
        assert_eq!(updated.output_tokens, 120);
        assert_eq!(updated.cached_tokens, 200);
        assert_eq!(updated.reasoning_tokens, 40);
        assert_eq!(updated.generation_ms, 1000);
        assert_eq!(updated.first_token_ms, 120);
        assert!(db.running_task_id(&session.id).unwrap().is_none());

        let artifact = db
            .upsert_artifact(NewArtifact {
                session_id: &session.id,
                task_id: Some(&task.id),
                name: "a.txt",
                path: "/tmp/ws/a.txt",
                relative_path: "a.txt",
                size: 5,
                mime: "text/plain",
            })
            .unwrap();
        let again = db
            .upsert_artifact(NewArtifact {
                session_id: &session.id,
                task_id: Some(&task.id),
                name: "a.txt",
                path: "/tmp/ws/a.txt",
                relative_path: "a.txt",
                size: 9,
                mime: "text/plain",
            })
            .unwrap();
        assert_eq!(artifact.id, again.id);
        assert_eq!(again.size, 9);
        assert_eq!(db.list_artifacts(&session.id).unwrap().len(), 1);
    }

    #[test]
    fn backfills_temp_generation_artifacts_from_steps() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("临时生图", None).unwrap();
        let task = db.create_task(&session.id, "画图").unwrap();
        let dir = std::env::temp_dir().join("openwork-generated");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("backfill-{}.png", new_id()));
        std::fs::write(&file, b"png").unwrap();
        let output = format!("已用 mock 生成图片：\n- {}（4 B）", file.display());
        let step = db
            .add_step(NewStep {
                task_id: &task.id,
                session_id: &session.id,
                kind: "tool",
                name: "generate_image",
                status: "running",
                detail: None,
                output: None,
            })
            .unwrap();
        db.set_step_status(&step.id, "completed", Some(&output))
            .unwrap();

        db.init().unwrap();
        let artifacts = db.list_artifacts(&session.id).unwrap();
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].task_id.as_deref(), Some(task.id.as_str()));
        assert_eq!(
            artifacts[0].name,
            file.file_name().unwrap().to_string_lossy()
        );
        db.init().unwrap();
        assert_eq!(db.list_artifacts(&session.id).unwrap().len(), 1);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn search_session_history_finds_user_and_assistant_messages_only() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("方案评审", None).unwrap();
        let insert = |role: &str, content: &str| {
            db.insert_message(NewMessage {
                session_id: &session.id,
                task_id: None,
                role,
                content,
                reasoning: None,
                tool_calls: None,
                tool_call_id: None,
                name: None,
                attachments: None,
            })
            .unwrap()
        };
        insert("user", "上周那版方案定的是先做自动化调度");
        insert("assistant", "好的，最终方案确定为分两期交付。");
        insert("tool", "方案工具输出不应被搜到");
        let hits = db.search_session_history("方案确定", 8).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].role, "assistant");
        assert_eq!(hits[0].session_title, "方案评审");
        let short = db.search_session_history("方案", 8).unwrap();
        assert!(short.iter().all(|hit| hit.role != "tool"));
        assert!(short.len() >= 2);
        assert!(db.search_session_history("不存在的词", 8).unwrap().is_empty());
    }
}
