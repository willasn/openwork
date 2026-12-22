use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{AppError, AppResult};

const CACHE_TTL: Duration = Duration::from_secs(300);
const OFFICE_LIBRARIES: [(&str, &str); 4] = [
    ("docx", "python-docx"),
    ("openpyxl", "openpyxl"),
    ("pptx", "python-pptx"),
    ("fitz", "pymupdf"),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonEnvironment {
    pub program: String,
    pub version: String,
    pub libraries: Vec<String>,
    pub missing_libraries: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEnvironment {
    pub os: String,
    pub arch: String,
    pub shell: String,
    pub node: Option<String>,
    pub python: Option<PythonEnvironment>,
    pub git: Option<String>,
}

fn command_version(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() && output.stdout.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next().unwrap_or("").trim().to_string();
    if line.is_empty() { None } else { Some(line) }
}

fn python_program() -> Option<&'static str> {
    if command_version("python", &["--version"]).is_some() {
        return Some("python");
    }
    if command_version("python3", &["--version"]).is_some() {
        return Some("python3");
    }
    None
}

fn python_libraries(program: &str) -> Vec<&'static str> {
    let script = "import importlib.util as u;print(','.join(n for n in ['docx','openpyxl','pptx','fitz'] if u.find_spec(n)))";
    let Ok(output) = Command::new(program)
        .args(["-c", script])
        .stdin(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let found = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let installed: Vec<&str> = found.split(',').map(str::trim).collect();
    OFFICE_LIBRARIES
        .iter()
        .filter(|(key, _)| installed.contains(key))
        .map(|(_, label)| *label)
        .collect()
}

fn probe_environment() -> RuntimeEnvironment {
    let shell = if cfg!(windows) {
        "cmd.exe（PowerShell 也可用）".to_string()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "sh".to_string())
    };
    let python = python_program().map(|program| {
        let version =
            command_version(program, &["--version"]).unwrap_or_else(|| program.to_string());
        let libraries = python_libraries(program);
        let missing_libraries = OFFICE_LIBRARIES
            .iter()
            .map(|(_, label)| *label)
            .filter(|label| !libraries.contains(label))
            .map(str::to_string)
            .collect();
        PythonEnvironment {
            program: program.to_string(),
            version,
            libraries: libraries.into_iter().map(str::to_string).collect(),
            missing_libraries,
        }
    });
    RuntimeEnvironment {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        shell,
        node: command_version("node", &["--version"]),
        python,
        git: command_version("git", &["--version"]),
    }
}

pub fn runtime_environment(refresh: bool) -> RuntimeEnvironment {
    static CACHE: OnceLock<Mutex<Option<(Instant, RuntimeEnvironment)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if !refresh {
        let guard = cache.lock().unwrap_or_else(|error| error.into_inner());
        if let Some((at, env)) = guard.as_ref()
            && at.elapsed() < CACHE_TTL
        {
            return env.clone();
        }
    }
    let env = probe_environment();
    {
        let mut guard = cache.lock().unwrap_or_else(|error| error.into_inner());
        *guard = Some((Instant::now(), env.clone()));
    }
    env
}

fn format_environment(env: &RuntimeEnvironment) -> String {
    let mut lines = vec![
        format!("- 系统：{} {}", env.os, env.arch),
        format!("- shell：{}", env.shell),
    ];
    lines.push(match &env.node {
        Some(version) => format!("- node：{version}"),
        None => "- node：未安装".to_string(),
    });
    lines.push(match &env.python {
        Some(python) => {
            if python.libraries.is_empty() {
                let names: Vec<&str> = OFFICE_LIBRARIES.iter().map(|(_, label)| *label).collect();
                format!("- python：{}（未检测到 {}）", python.version, names.join(" / "))
            } else {
                format!("- python：{}（已安装：{}）", python.version, python.libraries.join("、"))
            }
        }
        None => "- python：未安装".to_string(),
    });
    lines.push(match &env.git {
        Some(version) => format!("- git：{version}"),
        None => "- git：未安装".to_string(),
    });
    lines.join("\n")
}

/// Compact environment summary for the system prompt, cached for 5 minutes.
pub fn env_summary() -> String {
    format_environment(&runtime_environment(false))
}

#[tauri::command]
pub async fn get_runtime_environment(refresh: Option<bool>) -> AppResult<RuntimeEnvironment> {
    let refresh = refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || runtime_environment(refresh))
        .await
        .map_err(|error| AppError::msg(format!("检测运行环境失败：{error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_summary_contains_system_and_is_cached() {
        let first = env_summary();
        assert!(first.contains("系统："));
        assert!(first.contains("shell："));
        let second = env_summary();
        assert_eq!(first, second);
    }

    #[test]
    fn probe_environment_reports_os_and_shell() {
        let env = probe_environment();
        assert!(!env.os.is_empty());
        assert!(!env.arch.is_empty());
        assert!(!env.shell.is_empty());
        assert!(format_environment(&env).contains("shell："));
    }
}
