use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::error::{AppError, AppResult};
use crate::models::new_id;
use crate::state::AppState;

type SessionHandle = Box<dyn MasterPty + Send>;
type SessionWriter = Box<dyn Write + Send>;
type SessionChild = Box<dyn Child + Send + Sync>;

struct TerminalSession {
    master: SessionHandle,
    writer: SessionWriter,
    child: SessionChild,
}

struct SpawnedTerminal {
    master: SessionHandle,
    writer: SessionWriter,
    child: SessionChild,
    reader: Box<dyn Read + Send>,
}

fn spawn_terminal(shell: &str, cwd: &Path, cols: u16, rows: u16) -> AppResult<SpawnedTerminal> {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: rows.max(1),
            cols: cols.max(1),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|error| AppError::msg(format!("无法创建终端：{error}")))?;

    let command = build_shell_command(shell, cwd);
    let child = pair
        .slave
        .spawn_command(command)
        .map_err(|error| AppError::msg(format!("无法启动终端：{error}")))?;
    drop(pair.slave);

    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| AppError::msg(format!("无法读取终端输出：{error}")))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|error| AppError::msg(format!("无法写入终端：{error}")))?;

    Ok(SpawnedTerminal {
        master: pair.master,
        writer,
        child,
        reader,
    })
}

#[derive(Clone, Default)]
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, TerminalSession>>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    pub id: String,
    pub cwd: String,
    pub shell: String,
}

#[derive(Clone, Serialize)]
pub struct TerminalOutputPayload {
    pub id: String,
    pub data: String,
}

#[derive(Clone, Serialize)]
pub struct TerminalExitPayload {
    pub id: String,
}

fn default_shell() -> String {
    #[cfg(windows)]
    {
        if let Some(path) = std::env::var_os("PATH") {
            for name in ["pwsh.exe", "powershell.exe"] {
                if std::env::split_paths(&path).any(|dir| dir.join(name).is_file()) {
                    return name.to_string();
                }
            }
        }
        "powershell.exe".to_string()
    }
    #[cfg(not(windows))]
    {
        std::env::var("SHELL")
            .ok()
            .filter(|shell| !shell.trim().is_empty())
            .unwrap_or_else(|| "/bin/zsh".to_string())
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

fn normalize_cwd(cwd: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = cwd.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    cwd
}

fn resolve_cwd(
    state: &AppState,
    workspace_id: Option<&str>,
    session_id: Option<&str>,
) -> AppResult<PathBuf> {
    if let Some(id) = session_id.map(str::trim).filter(|id| !id.is_empty())
        && let Some(session) = state.db.get_session(id)?
        && session.worktree_path.is_some()
    {
        let roots = crate::agent::session_workspace_roots(&state.db, &session)?;
        if let Some(root) = roots.first()
            && root.path.is_dir()
        {
            return Ok(root.path.clone());
        }
        return Err(AppError::msg("工作树目录不可用，请移除工作树后重试"));
    }
    let workspace_folders = workspace_id
        .and_then(|id| state.db.get_workspace(id).ok().flatten())
        .map(|workspace| workspace.folders)
        .unwrap_or_default();
    for folder in workspace_folders {
        if let Ok(canonical) = PathBuf::from(folder).canonicalize() {
            if canonical.is_dir() {
                return Ok(canonical);
            }
        }
    }
    if let Ok(roots) = state.workspace.read() {
        if let Some(root) = roots.first() {
            if root.path.is_dir() {
                return Ok(root.path.clone());
            }
        }
    }
    Ok(home_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from(".")))
}

fn build_shell_command(shell: &str, cwd: &Path) -> CommandBuilder {
    let mut command = CommandBuilder::new(shell);
    #[cfg(not(windows))]
    {
        if let Some(name) = Path::new(shell).file_name().and_then(|name| name.to_str()) {
            if matches!(name, "zsh" | "bash" | "fish" | "ksh") {
                command.arg("-l");
            }
        }
    }
    command.cwd(cwd);
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command
}

impl TerminalManager {
    fn emit_output(app: &AppHandle, id: &str, data: String) {
        let _ = app.emit(
            "terminal-output",
            TerminalOutputPayload {
                id: id.to_string(),
                data,
            },
        );
    }

    fn emit_exit(app: &AppHandle, id: &str) {
        let _ = app.emit(
            "terminal-exit",
            TerminalExitPayload {
                id: id.to_string(),
            },
        );
    }

    pub fn create(
        &self,
        app: &AppHandle,
        cwd: PathBuf,
        cols: u16,
        rows: u16,
    ) -> AppResult<TerminalInfo> {
        let cwd = normalize_cwd(cwd);
        let shell = default_shell();
        let SpawnedTerminal {
            master,
            writer,
            child,
            mut reader,
        } = spawn_terminal(&shell, &cwd, cols, rows)?;

        let id = new_id();
        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| AppError::msg("终端状态不可用"))?;
            guard.insert(
                id.clone(),
                TerminalSession {
                    master,
                    writer,
                    child,
                },
            );
        }

        let sessions = self.sessions.clone();
        let app_handle = app.clone();
        let thread_id = id.clone();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        let data = String::from_utf8_lossy(&buffer[..count]).to_string();
                        if !data.is_empty() {
                            Self::emit_output(&app_handle, &thread_id, data);
                        }
                    }
                    Err(_) => break,
                }
            }
            if let Ok(mut guard) = sessions.lock() {
                if let Some(mut session) = guard.remove(&thread_id) {
                    let _ = session.child.kill();
                }
            }
            Self::emit_exit(&app_handle, &thread_id);
        });

        let cwd_display = cwd.to_string_lossy().to_string();
        Ok(TerminalInfo {
            id,
            cwd: cwd_display,
            shell,
        })
    }

    pub fn write(&self, id: &str, data: &str) -> AppResult<()> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| AppError::msg("终端状态不可用"))?;
        let session = guard
            .get_mut(id)
            .ok_or_else(|| AppError::msg("终端会话不存在或已关闭"))?;
        session
            .writer
            .write_all(data.as_bytes())
            .and_then(|_| session.writer.flush())
            .map_err(|error| AppError::msg(format!("写入终端失败：{error}")))
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| AppError::msg("终端状态不可用"))?;
        let session = guard
            .get(id)
            .ok_or_else(|| AppError::msg("终端会话不存在或已关闭"))?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(1),
                cols: cols.max(1),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| AppError::msg(format!("调整终端大小失败：{error}")))
    }

    pub fn kill(&self, id: &str) {
        let removed = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(id));
        if let Some(mut session) = removed {
            let _ = session.child.kill();
        }
    }
}

#[tauri::command]
pub fn terminal_create(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    session_id: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
) -> AppResult<TerminalInfo> {
    let cwd = resolve_cwd(&state, workspace_id.as_deref(), session_id.as_deref())?;
    state
        .terminals
        .create(&app, cwd, cols.unwrap_or(80), rows.unwrap_or(24))
}

#[tauri::command]
pub fn terminal_write(state: State<'_, AppState>, id: String, data: String) -> AppResult<()> {
    state.terminals.write(&id, &data)
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, AppState>,
    id: String,
    cols: u16,
    rows: u16,
) -> AppResult<()> {
    state.terminals.resize(&id, cols, rows)
}

#[tauri::command]
pub fn terminal_kill(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.terminals.kill(&id);
    Ok(())
}

#[tauri::command]
pub fn clipboard_read() -> AppResult<String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|error| AppError::msg(format!("读取剪贴板失败：{error}")))?;
    clipboard
        .get_text()
        .map_err(|error| AppError::msg(format!("读取剪贴板失败：{error}")))
}

#[tauri::command]
pub fn clipboard_write(text: String) -> AppResult<()> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|error| AppError::msg(format!("写入剪贴板失败：{error}")))?;
    clipboard
        .set_text(text)
        .map_err(|error| AppError::msg(format!("写入剪贴板失败：{error}")))
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn strips_verbatim_prefix_from_cwd() {
        assert_eq!(
            normalize_cwd(PathBuf::from(r"\\?\C:\work\erp")),
            PathBuf::from(r"C:\work\erp")
        );
        assert_eq!(
            normalize_cwd(PathBuf::from(r"\\?\UNC\server\share\dir")),
            PathBuf::from(r"\\server\share\dir")
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn pty_runs_shell_command_in_directory() {
        let dir = std::env::temp_dir();
        let SpawnedTerminal {
            mut writer,
            mut child,
            mut reader,
            ..
        } = spawn_terminal("/bin/sh", &dir, 80, 24).unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 2048];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                let chunk = String::from_utf8_lossy(&buffer[..count]).to_string();
                if sender.send(chunk).is_err() {
                    break;
                }
            }
        });
        writer
            .write_all(b"printf 'openwork''%s' '-ok'; exit\n")
            .unwrap();
        writer.flush().unwrap();

        let mut output = String::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !output.contains("openwork-ok") {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match receiver.recv_timeout(remaining) {
                Ok(chunk) => output.push_str(&chunk),
                Err(_) => break,
            }
        }
        let _ = child.kill();
        assert!(output.contains("openwork-ok"), "unexpected pty output: {output:?}");
    }
}
