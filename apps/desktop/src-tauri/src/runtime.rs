use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{AppError, AppResult};

const CACHE_TTL: Duration = Duration::from_secs(300);
const PIP_INDEX: &str = "https://pypi.tuna.tsinghua.edu.cn/simple";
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

pub(crate) fn python_program() -> Option<&'static str> {
    if command_version("python", &["--version"]).is_some() {
        return Some("python");
    }
    if command_version("python3", &["--version"]).is_some() {
        return Some("python3");
    }
    None
}

fn python_libraries(program: &str) -> Vec<&'static str> {
    let script = "import site,sys,importlib.util as u; sys.path.extend(site.getsitepackages()); print(','.join(n for n in ['docx','openpyxl','pptx','fitz'] if u.find_spec(n)))";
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
            let mut parts: Vec<String> = Vec::new();
            if !python.libraries.is_empty() {
                parts.push(format!("已安装：{}", python.libraries.join("、")));
            }
            if !python.missing_libraries.is_empty() {
                parts.push(format!("未安装：{}", python.missing_libraries.join("、")));
            }
            if parts.is_empty() {
                "- python：未安装 Office 库".to_string()
            } else {
                format!("- python：{}（{}）", python.version, parts.join("；"))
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

fn embedded_pth_file(program: &str) -> Option<std::path::PathBuf> {
    let output = Command::new(program)
        .args(["-c", "import sys; print(sys.executable)"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let executable = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let dir = std::path::Path::new(&executable).parent()?.to_path_buf();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.to_ascii_lowercase().ends_with("._pth"))
                .unwrap_or(false)
        })
}

/// Embedded Python ignores site-packages unless listed in its `._pth` file.
fn ensure_embedded_site_packages(program: &str) {
    let Some(pth) = embedded_pth_file(program) else {
        return;
    };
    let Ok(raw) = std::fs::read_to_string(&pth) else {
        return;
    };
    let has_site_packages = raw.lines().any(|line| {
        let line = line.trim().replace('/', "\\").to_ascii_lowercase();
        line == "lib\\site-packages"
    });
    if has_site_packages {
        return;
    }
    let mut updated = raw;
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str("Lib\\site-packages\n");
    let _ = std::fs::write(&pth, updated);
}

fn install_office_libraries_now() -> AppResult<RuntimeEnvironment> {
    let program = python_program()
        .ok_or_else(|| AppError::msg("未检测到 Python，请先安装 Python 3 后重试"))?;
    ensure_embedded_site_packages(program);
    let bootstrap = "import site,sys; sys.path.extend(site.getsitepackages()); from pip._internal.cli.main import main; sys.exit(main(sys.argv[1:]))";
    let mut command = Command::new(program);
    command
        .args([
            "-c",
            bootstrap,
            "install",
            "--disable-pip-version-check",
            "--quiet",
            "python-docx",
            "openpyxl",
            "python-pptx",
            "pymupdf",
            "-i",
            PIP_INDEX,
        ])
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|error| AppError::msg(format!("启动 pip 失败：{error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        let tail: String = {
            let chars: Vec<char> = detail.chars().collect();
            let start = chars.len().saturating_sub(600);
            chars[start..].iter().collect()
        };
        let message = if tail.trim().is_empty() {
            format!("pip 安装失败（退出码 {:?}）", output.status.code())
        } else {
            format!("pip 安装失败：{tail}")
        };
        return Err(AppError::msg(message));
    }
    Ok(runtime_environment(true))
}

#[tauri::command]
pub async fn install_office_libraries() -> AppResult<RuntimeEnvironment> {
    tauri::async_runtime::spawn_blocking(install_office_libraries_now)
        .await
        .map_err(|error| AppError::msg(format!("安装 Office 库失败：{error}")))?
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
