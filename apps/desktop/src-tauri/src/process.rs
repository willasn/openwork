use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::models::{new_id, now_iso};
use crate::permissions::{sanitized_env_vars};

const RING_LIMIT: usize = 256 * 1024;
const START_WAIT: Duration = Duration::from_secs(2);
const DEFAULT_OUTPUT_CHARS: usize = 8_000;
const MAX_OUTPUT_CHARS: usize = 40_000;
const MAX_WAIT_MS: u64 = 30_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub id: String,
    pub task_id: String,
    pub session_id: String,
    pub label: String,
    pub command: String,
    pub cwd: String,
    pub status: String,
    pub exit_code: Option<i64>,
    pub started_at: String,
    pub keep_alive: bool,
}

#[derive(Debug, Clone)]
pub struct OutputChunk {
    pub text: String,
    pub cursor: u64,
    pub running: bool,
    pub exit_code: Option<i64>,
}

struct SharedState {
    buffer: VecDeque<u8>,
    dropped: u64,
    total: u64,
    running: bool,
    reader_done: bool,
    exit_code: Option<i64>,
}

pub struct ManagedProcess {
    pub id: String,
    pub task_id: String,
    pub session_id: String,
    pub label: String,
    pub command: String,
    pub cwd: String,
    pub started_at: String,
    pub keep_alive: bool,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    _master: Mutex<Box<dyn MasterPty + Send>>,
    pid: Option<u32>,
}

impl ManagedProcess {
    fn status(&self) -> (bool, Option<i64>) {
        let (lock, _) = &*self.shared;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        (guard.running, guard.exit_code)
    }

    pub fn info(&self) -> ProcessInfo {
        let (running, exit_code) = self.status();
        ProcessInfo {
            id: self.id.clone(),
            task_id: self.task_id.clone(),
            session_id: self.session_id.clone(),
            label: self.label.clone(),
            command: self.command.clone(),
            cwd: self.cwd.clone(),
            status: if running { "running" } else { "exited" }.to_string(),
            exit_code,
            started_at: self.started_at.clone(),
            keep_alive: self.keep_alive,
        }
    }

    fn write_bytes(&self, bytes: &[u8]) -> AppResult<()> {
        let mut writer = self
            .writer
            .lock()
            .map_err(|_| AppError::msg("进程输入管道不可用"))?;
        writer
            .write_all(bytes)
            .and_then(|_| writer.flush())
            .map_err(|error| AppError::msg(format!("写入进程输入失败：{error}")))
    }

    fn kill_now(&self) {
        kill_tree(self.pid, &self.killer);
    }
}

fn kill_tree(pid: Option<u32>, killer: &Mutex<Box<dyn ChildKiller + Send + Sync>>) {
    if let Some(pid) = pid {
        #[cfg(windows)]
        {
            use std::process::{Command, Stdio};
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(unix)]
        {
            use std::process::{Command, Stdio};
            let _ = Command::new("kill")
                .args(["-TERM", &format!("-{pid}")])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    if let Ok(mut killer) = killer.lock() {
        let _ = killer.kill();
    }
}

/// Removes ANSI escape sequences and normalizes carriage returns for plain-text output.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    let mut prev: Option<char> = None;
                    for next in chars.by_ref() {
                        if next == '\u{07}' || (prev == Some('\u{1b}') && next == '\\') {
                            break;
                        }
                        prev = Some(next);
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            _ => out.push(ch),
        }
    }
    out
}

pub type ProcessChangeHook = Arc<dyn Fn(ProcessInfo) + Send + Sync>;

#[derive(Clone)]
pub struct ProcessManager {
    processes: Arc<Mutex<HashMap<String, Arc<ManagedProcess>>>>,
    on_change: Arc<Mutex<Option<ProcessChangeHook>>>,
}

impl Default for ProcessManager {
    fn default() -> Self {
        Self {
            processes: Arc::new(Mutex::new(HashMap::new())),
            on_change: Arc::new(Mutex::new(None)),
        }
    }
}

impl ProcessManager {
    pub fn set_on_change(&self, hook: ProcessChangeHook) {
        *self
            .on_change
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(hook);
    }

    pub fn info(&self, id: &str) -> AppResult<ProcessInfo> {
        Ok(self.get(id)?.info())
    }

    fn spawn_inner(
        &self,
        task_id: &str,
        session_id: &str,
        command: &str,
        cwd: &Path,
        shell: Option<&str>,
        label: Option<&str>,
        keep_alive: bool,
    ) -> AppResult<Arc<ManagedProcess>> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 30,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| AppError::msg(format!("无法创建进程终端：{error}")))?;

        let mut builder = if cfg!(target_os = "windows") {
            let shell = shell
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("cmd.exe");
            let mut builder = CommandBuilder::new(shell);
            builder.arg("/C");
            builder.arg(format!("chcp 65001>nul & {command}"));
            builder
        } else {
            let shell = shell
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .or_else(|| std::env::var("SHELL").ok())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "/bin/sh".to_string());
            let mut builder = CommandBuilder::new(shell);
            builder.arg("-c");
            builder.arg(command);
            builder
        };
        builder.cwd(cwd);
        builder.env_clear();
        for (key, value) in sanitized_env_vars() {
            builder.env(key, value);
        }
        builder.env("TERM", "xterm-256color");
        builder.env("COLORTERM", "truecolor");
        if cfg!(target_os = "windows") {
            builder.env("PYTHONUTF8", "1");
            builder.env("PYTHONIOENCODING", "utf-8");
        }

        let mut child = pair
            .slave
            .spawn_command(builder)
            .map_err(|error| AppError::msg(format!("无法启动后台进程：{error}")))?;
        drop(pair.slave);

        let pid = child.process_id();
        let killer = child.clone_killer();
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| AppError::msg(format!("无法读取进程输出：{error}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|error| AppError::msg(format!("无法写入进程输入：{error}")))?;

        let id = new_id();
        let label_text = label
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| command.chars().take(40).collect());
        let started_at = now_iso();
        let cwd_text = cwd.to_string_lossy().to_string();
        let shared = Arc::new((
            Mutex::new(SharedState {
                buffer: VecDeque::new(),
                dropped: 0,
                total: 0,
                running: true,
                reader_done: false,
                exit_code: None,
            }),
            Condvar::new(),
        ));

        {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => {
                            let (lock, condvar) = &*shared;
                            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                            state.buffer.extend(&chunk[..count]);
                            state.total += count as u64;
                            while state.buffer.len() > RING_LIMIT {
                                state.buffer.pop_front();
                                state.dropped += 1;
                            }
                            condvar.notify_all();
                        }
                    }
                }
                let (lock, condvar) = &*shared;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.reader_done = true;
                condvar.notify_all();
            });
        }
        {
            let shared = shared.clone();
            let waiter_info = ProcessInfo {
                id: id.clone(),
                task_id: task_id.to_string(),
                session_id: session_id.to_string(),
                label: label_text.clone(),
                command: command.to_string(),
                cwd: cwd_text.clone(),
                status: "exited".to_string(),
                exit_code: None,
                started_at: started_at.clone(),
                keep_alive,
            };
            let on_change = self.on_change.clone();
            std::thread::spawn(move || {
                let status = child.wait();
                let exit_code = status.ok().map(|status| status.exit_code() as i64);
                let (lock, condvar) = &*shared;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.exit_code = exit_code;
                state.running = false;
                condvar.notify_all();
                drop(state);
                if let Some(callback) = on_change.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                    let mut info = waiter_info;
                    info.exit_code = exit_code;
                    callback(info);
                }
            });
        }

        let process = Arc::new(ManagedProcess {
            id,
            task_id: task_id.to_string(),
            session_id: session_id.to_string(),
            label: label_text,
            command: command.to_string(),
            cwd: cwd_text,
            started_at,
            keep_alive,
            shared,
            writer: Mutex::new(writer),
            killer: Mutex::new(killer),
            _master: Mutex::new(pair.master),
            pid,
        });
        Ok(process)
    }

    fn insert(&self, process: Arc<ManagedProcess>) -> AppResult<()> {
        let mut guard = self
            .processes
            .lock()
            .map_err(|_| AppError::msg("进程管理状态不可用"))?;
        if guard.len() >= 100 {
            guard.retain(|_, item| {
                let (running, _) = item.status();
                running || item.keep_alive
            });
        }
        guard.insert(process.id.clone(), process);
        Ok(())
    }

    fn get(&self, id: &str) -> AppResult<Arc<ManagedProcess>> {
        self.processes
            .lock()
            .map_err(|_| AppError::msg("进程管理状态不可用"))?
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::msg(format!("进程不存在或已清理：{id}")))
    }

    /// Starts a long-lived process and waits briefly so short-lived commands
    /// can return their exit status immediately.
    pub fn start(
        &self,
        task_id: &str,
        session_id: &str,
        command: &str,
        cwd: &Path,
        shell: Option<&str>,
        label: Option<&str>,
        keep_alive: bool,
    ) -> AppResult<(ProcessInfo, OutputChunk)> {
        let process = self.spawn_inner(
            task_id, session_id, command, cwd, shell, label, keep_alive,
        )?;
        self.insert(process.clone())?;
        let (lock, condvar) = &*process.shared;
        let deadline = Instant::now() + START_WAIT;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        while (state.running || !state.reader_done) && Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let (guard, _) = condvar
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
        }
        drop(state);
        let info = process.info();
        let chunk = read_chunk(&process, Some(0), Duration::ZERO, DEFAULT_OUTPUT_CHARS)?;
        Ok((info, chunk))
    }

    pub fn read(
        &self,
        id: &str,
        cursor: Option<u64>,
        wait_ms: Option<u64>,
        max_chars: Option<usize>,
    ) -> AppResult<OutputChunk> {
        let process = self.get(id)?;
        let wait = Duration::from_millis(wait_ms.unwrap_or(0).min(MAX_WAIT_MS));
        let max_chars = max_chars
            .unwrap_or(DEFAULT_OUTPUT_CHARS)
            .clamp(1, MAX_OUTPUT_CHARS);
        read_chunk(&process, cursor, wait, max_chars)
    }

    pub fn input(&self, id: &str, data: &str) -> AppResult<()> {
        let process = self.get(id)?;
        let (running, _) = process.status();
        if !running {
            return Err(AppError::msg("进程已退出，无法写入输入"));
        }
        let payload = if cfg!(target_os = "windows") {
            data.replace("\r\n", "\r").replace('\n', "\r")
        } else {
            data.to_string()
        };
        process.write_bytes(payload.as_bytes())
    }

    pub fn interrupt(&self, id: &str) -> AppResult<()> {
        let process = self.get(id)?;
        process.write_bytes(&[0x03])
    }

    pub fn stop(&self, id: &str) -> AppResult<ProcessInfo> {
        let process = self.get(id)?;
        process.kill_now();
        let (lock, condvar) = &*process.shared;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        while state.running && Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let (guard, _) = condvar
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
        }
        drop(state);
        if process.status().0 {
            kill_tree(process.pid, &process.killer);
        }
        Ok(process.info())
    }

    pub fn list(&self, task_id: Option<&str>, session_id: Option<&str>) -> Vec<ProcessInfo> {
        let Ok(guard) = self.processes.lock() else {
            return Vec::new();
        };
        let mut out: Vec<ProcessInfo> = guard
            .values()
            .filter(|process| {
                task_id.is_none_or(|task| process.task_id == task)
                    && session_id.is_none_or(|session| process.session_id == session)
            })
            .map(|process| process.info())
            .collect();
        out.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        out
    }

    pub fn stop_task_processes(&self, task_id: &str) {
        let ids: Vec<String> = {
            let Ok(guard) = self.processes.lock() else {
                return;
            };
            guard
                .values()
                .filter(|process| process.task_id == task_id && !process.keep_alive)
                .map(|process| process.id.clone())
                .collect()
        };
        for id in ids {
            let _ = self.stop(&id);
        }
    }
}

fn read_chunk(
    process: &ManagedProcess,
    cursor: Option<u64>,
    wait: Duration,
    max_chars: usize,
) -> AppResult<OutputChunk> {
    let (lock, condvar) = &*process.shared;
    let requested = cursor.unwrap_or(0);
    let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
    let deadline = Instant::now() + wait;
    loop {
        let has_new = state.total > requested;
        if has_new || (!state.running && state.reader_done) {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        let (guard, _) = condvar
            .wait_timeout(state, remaining)
            .unwrap_or_else(|e| e.into_inner());
        state = guard;
    }
    let start = requested.max(state.dropped);
    let end = state.total;
    let mut bytes_taken: usize = 0;
    let mut text = String::new();
    if start < end {
        let from = (start - state.dropped) as usize;
        let to = (end - state.dropped).min(state.buffer.len() as u64) as usize;
        let mut raw: Vec<u8> = Vec::with_capacity(to.saturating_sub(from));
        for byte in state.buffer.iter().skip(from).take(to.saturating_sub(from)) {
            raw.push(*byte);
            if raw.len() >= max_chars.saturating_mul(4) {
                break;
            }
        }
        bytes_taken = raw.len();
        let decoded = String::from_utf8_lossy(&raw);
        let cleaned = strip_ansi(&decoded);
        text = if cleaned.chars().count() > max_chars {
            cleaned.chars().take(max_chars).collect()
        } else {
            cleaned
        };
    }
    let chunk = OutputChunk {
        text,
        cursor: start + bytes_taken as u64,
        running: state.running,
        exit_code: state.exit_code,
    };
    Ok(chunk)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessView {
    #[serde(flatten)]
    pub process: ProcessInfo,
    pub output: String,
}

#[tauri::command]
pub fn list_agent_processes(
    state: tauri::State<'_, crate::state::AppState>,
    session_id: String,
) -> Vec<ProcessView> {
    state
        .processes
        .list(None, Some(&session_id))
        .into_iter()
        .map(|info| {
            let output = state
                .processes
                .read(&info.id, Some(0), Some(0), Some(8000))
                .map(|chunk| chunk.text)
                .unwrap_or_default();
            ProcessView {
                process: info,
                output,
            }
        })
        .collect()
}

#[tauri::command]
pub fn stop_agent_process(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::state::AppState>,
    process_id: String,
) -> AppResult<ProcessInfo> {
    use tauri::Emitter;
    let info = state.processes.stop(&process_id)?;
    let event = crate::models::AgentEvent::ProcessUpdated {
        session_id: info.session_id.clone(),
        task_id: info.task_id.clone(),
        process: crate::models::ProcessSnapshot::from_info(&info),
        delta: None,
        cursor: 0,
    };
    let _ = app.emit(event.name(), event);
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_removes_control_sequences() {
        let raw = "\u{1b}[32mhello\u{1b}[0m\r\nworld\u{1b}]0;title\u{07}!";
        assert_eq!(strip_ansi(raw), "hello\nworld!");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn starts_reads_inputs_interrupts_and_stops() {
        let dir = std::env::temp_dir();
        let manager = ProcessManager::default();
        #[cfg(target_os = "windows")]
        let command = {
            let bat = dir.join(format!("openwork-proc-test-{}.cmd", new_id()));
            std::fs::write(
                &bat,
                "@echo off\r\nsetlocal enabledelayedexpansion\r\necho ready\r\nset /p line=\r\necho got:!line!\r\nping -n 30 127.0.0.1 >nul\r\n",
            )
            .unwrap();
            format!("call {}", bat.to_string_lossy())
        };
        #[cfg(not(target_os = "windows"))]
        let command = "printf 'ready\\n'; read line; printf 'got:%s\\n' \"$line\"; sleep 30";
        let (info, first) = manager
            .start("task-1", "session-1", &command, &dir, None, Some("demo"), false)
            .unwrap();
        assert_eq!(info.status, "running", "output: {:?} info: {:?}", first.text, info);
        assert!(first.cursor > 0 || first.text.contains("ready"));
        let mut text = first.text.clone();
        let mut cursor = first.cursor;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !text.contains("ready") && Instant::now() < deadline {
            let chunk = manager.read(&info.id, Some(cursor), Some(200), None).unwrap();
            text.push_str(&chunk.text);
            cursor = chunk.cursor;
        }
        assert!(text.contains("ready"), "unexpected output: {text:?}");
        manager.input(&info.id, "ping\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut echoed = String::new();
        let mut cursor2 = cursor;
        while !echoed.contains("got:ping") && Instant::now() < deadline {
            let chunk = manager.read(&info.id, Some(cursor2), Some(200), None).unwrap();
            echoed.push_str(&chunk.text);
            cursor2 = chunk.cursor;
        }
        assert!(echoed.contains("got:ping"), "unexpected echo: {echoed:?}");
        let stopped = manager.stop(&info.id).unwrap();
        assert_eq!(stopped.status, "exited");
        assert!(manager.list(Some("task-1"), None).len() == 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn short_command_returns_exit_code_immediately() {
        let dir = std::env::temp_dir();
        let manager = ProcessManager::default();
        #[cfg(target_os = "windows")]
        let command = "echo done & exit /b 3";
        #[cfg(not(target_os = "windows"))]
        let command = "echo done; exit 3";
        let (info, chunk) = manager
            .start("task-2", "session-2", command, &dir, None, None, false)
            .unwrap();
        assert_eq!(info.status, "exited");
        assert_eq!(chunk.exit_code, Some(3));
        assert!(chunk.text.contains("done"), "output: {:?}", chunk.text);
        assert!(!chunk.running);
    }
}
