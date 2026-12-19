use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};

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
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                title TEXT NOT NULL,
                status TEXT NOT NULL,
                error TEXT,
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
                tool_calls TEXT,
                tool_call_id TEXT,
                name TEXT,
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
        Ok(())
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

    // ---------- sessions ----------

    pub fn create_session(&self, title: &str) -> AppResult<Session> {
        let now = now_iso();
        let session = Session {
            id: new_id(),
            title: title.to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        let conn = self.conn();
        conn.execute(
            "INSERT INTO sessions(id, title, created_at, updated_at) VALUES(?1, ?2, ?3, ?4)",
            params![
                session.id,
                session.title,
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
            created_at: row.get(2)?,
            updated_at: row.get(3)?,
        })
    }

    pub fn list_sessions(&self) -> AppResult<Vec<Session>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, title, created_at, updated_at FROM sessions
             ORDER BY updated_at DESC, created_at DESC",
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
                "SELECT id, title, created_at, updated_at FROM sessions WHERE id = ?1",
                params![id],
                Self::session_from_row,
            )
            .optional()?)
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

    // ---------- messages ----------

    fn message_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
        let tool_calls_raw: Option<String> = row.get(6)?;
        let tool_calls = tool_calls_raw.and_then(|raw| serde_json::from_str(&raw).ok());
        Ok(Message {
            seq: row.get(0)?,
            id: row.get(1)?,
            session_id: row.get(2)?,
            task_id: row.get(3)?,
            role: row.get(4)?,
            content: row.get(5)?,
            tool_calls,
            tool_call_id: row.get(7)?,
            name: row.get(8)?,
            created_at: row.get(9)?,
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
        conn.execute(
            "INSERT INTO messages(id, session_id, task_id, role, content, tool_calls, tool_call_id, name, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                msg.session_id,
                msg.task_id,
                msg.role,
                msg.content,
                tool_calls_raw,
                msg.tool_call_id,
                msg.name,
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
            tool_calls: msg.tool_calls.cloned(),
            tool_call_id: msg.tool_call_id.map(str::to_string),
            name: msg.name.map(str::to_string),
            created_at,
        })
    }

    pub fn list_messages(&self, session_id: &str) -> AppResult<Vec<Message>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT seq, id, session_id, task_id, role, content, tool_calls, tool_call_id, name, created_at
             FROM messages WHERE session_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], Self::message_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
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
                    snippet: truncate_chars(&content, 80),
                    created_at: row.get(4)?,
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
        let task = Task {
            id: new_id(),
            session_id: session_id.to_string(),
            title: title.to_string(),
            status: TASK_RUNNING.to_string(),
            error: None,
            created_at: now_iso(),
            finished_at: None,
            steps: Vec::new(),
        };
        let conn = self.conn();
        conn.execute(
            "INSERT INTO tasks(id, session_id, title, status, error, created_at, finished_at)
             VALUES(?1, ?2, ?3, ?4, NULL, ?5, NULL)",
            params![
                task.id,
                task.session_id,
                task.title,
                task.status,
                task.created_at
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

    fn task_by_id(conn: &Connection, id: &str) -> AppResult<Option<Task>> {
        let task = conn
            .query_row(
                "SELECT id, session_id, title, status, error, created_at, finished_at
                 FROM tasks WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Task {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        title: row.get(2)?,
                        status: row.get(3)?,
                        error: row.get(4)?,
                        created_at: row.get(5)?,
                        finished_at: row.get(6)?,
                        steps: Vec::new(),
                    })
                },
            )
            .optional()?;
        match task {
            Some(mut task) => {
                task.steps = Self::steps_for_task(conn, &task.id)?;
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

    pub fn recover_interrupted_tasks(&self) -> AppResult<usize> {
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE tasks SET status = ?1, error = ?2, finished_at = ?3
             WHERE status IN (?4, ?5)",
            params![
                TASK_FAILED,
                "应用在任务执行期间退出，任务已中断，请重新发送。",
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
            "INSERT INTO audit_log(id, session_id, task_id, tool, command, cwd, decision, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                audit.session_id,
                audit.task_id,
                audit.tool,
                audit.command,
                audit.cwd,
                audit.decision,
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
            "SELECT seq, id, session_id, task_id, tool, command, cwd, decision, exit_code,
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
                exit_code: row.get(8)?,
                duration_ms: row.get(9)?,
                output_preview: row.get(10)?,
                created_at: row.get(11)?,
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

    #[test]
    fn session_message_and_search_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("新对话").unwrap();
        db.insert_message(NewMessage {
            session_id: &session.id,
            task_id: None,
            role: "user",
            content: "帮我整理本周的项目进度周报",
            tool_calls: None,
            tool_call_id: None,
            name: None,
        })
        .unwrap();
        let messages = db.list_messages(&session.id).unwrap();
        assert_eq!(messages.len(), 1);

        let hits = db.search_messages("项目进度", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session_id, session.id);

        let short_hits = db.search_messages("周报", 10).unwrap();
        assert_eq!(short_hits.len(), 1);
    }

    #[test]
    fn deleting_session_cascades_and_clears_fts() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("测试").unwrap();
        db.insert_message(NewMessage {
            session_id: &session.id,
            task_id: None,
            role: "user",
            content: "alpha beta gamma delta",
            tool_calls: None,
            tool_call_id: None,
            name: None,
        })
        .unwrap();
        assert_eq!(db.search_messages("beta", 10).unwrap().len(), 1);
        db.delete_session(&session.id).unwrap();
        assert!(db.search_messages("beta", 10).unwrap().is_empty());
    }

    #[test]
    fn interrupted_tasks_are_marked_failed() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("新对话").unwrap();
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
        assert_eq!(recovered.status, TASK_FAILED);
        assert!(recovered.error.unwrap().contains("中断"));
        assert_eq!(recovered.steps[0].id, step.id);
        assert_eq!(recovered.steps[0].status, "failed");
    }

    #[test]
    fn task_steps_and_artifacts_update() {
        let db = Db::open_in_memory().unwrap();
        let session = db.create_session("新对话").unwrap();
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
        assert!(db.running_task_id(&session.id).unwrap().as_deref() == Some(task.id.as_str()));
        let updated = db.set_task_status(&task.id, TASK_COMPLETED, None).unwrap();
        assert_eq!(updated.steps.len(), 1);
        assert_eq!(updated.steps[0].status, "completed");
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
}
