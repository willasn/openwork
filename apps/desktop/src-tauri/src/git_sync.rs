use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::error::{AppError, AppResult};
use crate::models::{GitSyncConfig, GitSyncInput, GitSyncResult};

const SYNC_DIR: &str = "openwork";
static SYNC_GENERATION: AtomicU64 = AtomicU64::new(0);

/// 开发模式（tauri dev / cargo run）启动时跳过首次同步，定时与改动触发的自动同步保持生效。
pub fn is_dev_build() -> bool {
    cfg!(dev)
}

pub fn next_sync_generation() -> u64 {
    SYNC_GENERATION.fetch_add(1, Ordering::SeqCst) + 1
}

pub fn current_sync_generation() -> u64 {
    SYNC_GENERATION.load(Ordering::SeqCst)
}

/// 串行化手动与自动同步，避免并发 push 互相覆盖。
pub fn sync_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub struct RepoInfo {
    pub full_name: String,
    pub default_branch: String,
}

fn valid_repo_part(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn is_bare_repo(value: &str) -> bool {
    let parts: Vec<&str> = value.split('/').collect();
    parts.len() == 2 && parts.iter().all(|part| valid_repo_part(part))
}

fn validate_remote_url(url: &str) -> AppResult<()> {
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(AppError::msg("请填写 HTTPS 仓库地址"));
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(AppError::msg("仅支持 HTTPS 仓库地址"));
    }
    if rest.chars().any(|ch| ch.is_whitespace()) {
        return Err(AppError::msg("仓库地址不能包含空白字符"));
    }
    let rest = rest.trim_end_matches('/');
    let Some((authority, path)) = rest.split_once('/') else {
        return Err(AppError::msg("仓库地址缺少仓库路径"));
    };
    if authority.is_empty() {
        return Err(AppError::msg("仓库地址缺少主机名"));
    }
    if authority.contains('@') {
        return Err(AppError::msg("仓库地址请勿包含凭据，用户名与令牌请填写在对应输入框"));
    }
    if path.contains('?') || path.contains('#') {
        return Err(AppError::msg("仓库地址不能包含查询参数"));
    }
    let segments = path.split('/').filter(|segment| !segment.is_empty()).count();
    if segments < 2 {
        return Err(AppError::msg("仓库地址应包含 owner/repo 路径"));
    }
    Ok(())
}

pub fn normalize_repo(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::msg("请填写仓库地址"));
    }
    let candidate = if value.contains("://") {
        value.to_string()
    } else if value.starts_with("github.com/") {
        format!("https://{value}")
    } else if is_bare_repo(value) {
        format!("https://github.com/{value}")
    } else {
        return Err(AppError::msg("请填写 HTTPS 仓库地址，如 https://github.com/owner/repo.git"));
    };
    validate_remote_url(&candidate)?;
    Ok(candidate.trim_end_matches('/').to_string())
}

pub fn repo_display(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let rest = rest.trim_end_matches('/');
    rest.strip_suffix(".git").unwrap_or(rest).to_string()
}

pub fn normalize_branch(raw: &str) -> AppResult<String> {
    let branch = raw.trim();
    let branch = if branch.is_empty() { "main" } else { branch };
    if branch.len() > 120
        || branch.starts_with('/')
        || branch.ends_with('/')
        || branch.starts_with('.')
        || branch.ends_with('.')
        || branch.starts_with('-')
        || branch.contains("..")
        || branch.contains("//")
        || branch.contains("@{")
        || !branch
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/'))
    {
        return Err(AppError::msg("分支名称无效"));
    }
    Ok(branch.to_string())
}

pub fn resolve_input(input: &GitSyncInput, existing: &GitSyncConfig) -> AppResult<GitSyncConfig> {
    let username = input.username.trim().to_string();
    if username.is_empty() {
        return Err(AppError::msg("请填写用户名"));
    }
    let email = input.email.trim().to_string();
    if email.is_empty() || !email.contains('@') {
        return Err(AppError::msg("请填写有效的邮箱"));
    }
    let password = input
        .password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let saved = existing.password.trim();
            if saved.is_empty() {
                None
            } else {
                Some(saved.to_string())
            }
        })
        .ok_or_else(|| AppError::msg("请填写密码或访问令牌"))?;
    let sync_key = input
        .sync_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| existing.sync_key.trim().to_string());
    let repo = normalize_repo(&input.repo)?;
    let branch = normalize_branch(&input.branch)?;
    let same_target = existing.repo.eq_ignore_ascii_case(&repo)
        && existing.branch == branch
        && existing.sync_key.trim() == sync_key;
    Ok(GitSyncConfig {
        username,
        password,
        sync_key,
        email,
        repo,
        branch,
        auto_sync: input.auto_sync.unwrap_or(existing.auto_sync),
        last_sync_commit: if same_target {
            existing.last_sync_commit.clone()
        } else {
            String::new()
        },
        last_sync_digest: if same_target {
            existing.last_sync_digest.clone()
        } else {
            String::new()
        },
    })
}

pub fn validate_saved_config(config: &GitSyncConfig) -> AppResult<GitSyncConfig> {
    let input = GitSyncInput {
        username: config.username.clone(),
        password: Some(config.password.clone()),
        sync_key: Some(config.sync_key.clone()),
        email: config.email.clone(),
        repo: config.repo.clone(),
        branch: config.branch.clone(),
        auto_sync: Some(config.auto_sync),
    };
    resolve_input(&input, config)
}

pub fn sync_digest(files: &[(String, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    for (path, bytes) in sorted {
        feed(path.as_bytes());
        feed(&[0]);
        feed(bytes);
        feed(&[0xff]);
    }
    format!("{hash:016x}")
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn apply_auth(cmd: &mut Command, config: &GitSyncConfig) {
    let raw = format!("{}:{}", config.username, config.password);
    let token = base64::engine::general_purpose::STANDARD.encode(raw);
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.env("GIT_CONFIG_COUNT", "2");
    cmd.env("GIT_CONFIG_KEY_0", "credential.helper");
    cmd.env("GIT_CONFIG_VALUE_0", "");
    cmd.env("GIT_CONFIG_KEY_1", "http.extraHeader");
    cmd.env("GIT_CONFIG_VALUE_1", format!("Authorization: Basic {token}"));
}

fn classify_git_error(stderr: &str, context: &str) -> AppError {
    let lower = stderr.to_ascii_lowercase();
    let auth_markers = [
        "authentication failed",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "http basic: access denied",
        "invalid username or password",
        "returned error: 401",
        "returned error: 403",
        "permission denied",
    ];
    if auth_markers.iter().any(|marker| lower.contains(marker)) {
        return AppError::msg("认证失败：用户名、密码或令牌无效，或没有仓库访问权限");
    }
    let network_markers = [
        "could not resolve host",
        "failed to connect",
        "connection refused",
        "connection timed out",
        "operation timed out",
        "network is unreachable",
        "unable to access",
    ];
    if network_markers.iter().any(|marker| lower.contains(marker)) {
        return AppError::msg("无法连接仓库：请检查仓库地址、证书与网络");
    }
    if lower.contains("non-fast-forward")
        || lower.contains("[rejected]")
        || lower.contains("fetch first")
        || lower.contains("failed to push some refs")
    {
        return AppError::msg("推送被拒绝：远端分支存在新提交或受到保护");
    }
    let detail = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .last()
        .unwrap_or("未知错误")
        .chars()
        .take(240)
        .collect::<String>();
    AppError::msg(format!("{context}失败：{detail}"))
}

async fn run_git(cmd: &mut Command, context: &str) -> AppResult<String> {
    let output = cmd.output().await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::msg("未检测到 Git，请先安装 Git")
        } else {
            AppError::msg(format!("{context}失败：{error}"))
        }
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_git_error(&stderr, context));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

struct RemoteInfo {
    default_branch: Option<String>,
    heads: Vec<String>,
    branch_shas: Vec<(String, String)>,
}

async fn list_remote(config: &GitSyncConfig) -> AppResult<RemoteInfo> {
    let mut cmd = Command::new("git");
    cmd.args([
        "ls-remote",
        "--symref",
        &config.repo,
        "HEAD",
        "refs/heads/*",
    ]);
    apply_auth(&mut cmd, config);
    let stdout = run_git(&mut cmd, "访问仓库").await?;
    let mut info = RemoteInfo {
        default_branch: None,
        heads: Vec::new(),
        branch_shas: Vec::new(),
    };
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("ref: ") {
            if let Some(branch) = rest
                .split_whitespace()
                .next()
                .and_then(|name| name.strip_prefix("refs/heads/"))
            {
                info.default_branch = Some(branch.to_string());
            }
        } else if let Some((sha, name)) = line.split_once('\t') {
            if let Some(branch) = name.trim().strip_prefix("refs/heads/") {
                info.heads.push(branch.to_string());
                info.branch_shas
                    .push((branch.to_string(), sha.trim().to_string()));
            }
        }
    }
    Ok(info)
}

pub async fn verify_repo(config: &GitSyncConfig) -> AppResult<RepoInfo> {
    let remote = list_remote(config).await?;
    Ok(RepoInfo {
        full_name: repo_display(&config.repo),
        default_branch: remote
            .default_branch
            .unwrap_or_else(|| config.branch.clone()),
    })
}

fn write_sync_files(root: &Path, files: &[(String, Vec<u8>)]) -> AppResult<()> {
    let sync_root = root.join(SYNC_DIR);
    if sync_root.exists() {
        std::fs::remove_dir_all(&sync_root)?;
    }
    for (relative, bytes) in files {
        let mut path = sync_root.clone();
        let mut valid = true;
        for component in Path::new(relative.trim_start_matches('/')).components() {
            match component {
                Component::Normal(part) => path.push(part),
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if !valid {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, bytes)?;
    }
    Ok(())
}

pub async fn sync_to_repo(
    config: &GitSyncConfig,
    files: &[(String, Vec<u8>)],
    expected_base: Option<&str>,
) -> AppResult<GitSyncResult> {
    let remote = list_remote(config).await?;
    let workdir = TempDir(std::env::temp_dir().join(format!(
        "openwork-git-sync-{}",
        crate::models::new_id()
    )));
    std::fs::create_dir_all(&workdir.0)?;
    let dir = workdir.0.as_path();

    let mut init = Command::new("git");
    init.args(["init", "-q"]).current_dir(dir);
    run_git(&mut init, "初始化本地仓库").await?;

    let mut add_remote = Command::new("git");
    add_remote
        .args(["remote", "add", "origin", &config.repo])
        .current_dir(dir);
    run_git(&mut add_remote, "配置远程仓库").await?;

    let branch = config.branch.clone();
    let base = if remote.heads.iter().any(|head| head == &branch) {
        Some(branch.clone())
    } else {
        remote
            .default_branch
            .clone()
            .or_else(|| remote.heads.first().cloned())
    };
    match base {
        Some(base_branch) => {
            let mut fetch = Command::new("git");
            fetch
                .args([
                    "fetch",
                    "-q",
                    "--depth=1",
                    "origin",
                    &format!("refs/heads/{base_branch}"),
                ])
                .current_dir(dir);
            apply_auth(&mut fetch, config);
            run_git(&mut fetch, "读取远端分支").await?;

            let mut checkout = Command::new("git");
            checkout
                .args(["checkout", "-q", "-B", &branch, "FETCH_HEAD"])
                .current_dir(dir);
            run_git(&mut checkout, "检出分支").await?;
        }
        None => {
            let mut symbolic = Command::new("git");
            symbolic
                .args(["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])
                .current_dir(dir);
            run_git(&mut symbolic, "初始化分支").await?;
        }
    }
    if let Some(expected) = expected_base {
        let mut rev_parse = Command::new("git");
        rev_parse.args(["rev-parse", "HEAD"]).current_dir(dir);
        let current = run_git(&mut rev_parse, "读取远端提交").await?;
        if current.trim() != expected {
            return Err(AppError::msg("远端有更新，需要重新合并"));
        }
    }

    write_sync_files(dir, files)?;

    let mut add = Command::new("git");
    add.args(["add", "-A"]).current_dir(dir);
    run_git(&mut add, "暂存同步文件").await?;

    let message = format!(
        "chore(openwork): sync models, MCP and skills ({})",
        chrono::Utc::now().format("%Y-%m-%d %H:%M UTC")
    );
    let mut commit = Command::new("git");
    commit
        .args([
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            &message,
        ])
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", &config.username)
        .env("GIT_AUTHOR_EMAIL", &config.email)
        .env("GIT_COMMITTER_NAME", &config.username)
        .env("GIT_COMMITTER_EMAIL", &config.email);
    run_git(&mut commit, "创建提交").await?;

    let mut push = Command::new("git");
    push.args(["push", "-q", "origin", &format!("HEAD:refs/heads/{branch}")])
        .current_dir(dir);
    apply_auth(&mut push, config);
    run_git(&mut push, "推送分支").await?;

    let mut rev_parse = Command::new("git");
    rev_parse.args(["rev-parse", "HEAD"]).current_dir(dir);
    let commit_sha = run_git(&mut rev_parse, "读取提交标识").await?.trim().to_string();

    Ok(GitSyncResult {
        full_name: repo_display(&config.repo),
        branch,
        files: files.len(),
        commit: commit_sha,
    })
}

pub struct RemoteSnapshot {
    pub commit: String,
    pub files: Vec<(String, Vec<u8>)>,
}

pub async fn remote_branch_head(config: &GitSyncConfig) -> AppResult<Option<String>> {
    let remote = list_remote(config).await?;
    Ok(remote
        .branch_shas
        .into_iter()
        .find(|(name, _)| name == &config.branch)
        .map(|(_, sha)| sha))
}

pub async fn fetch_remote_snapshot(config: &GitSyncConfig) -> AppResult<RemoteSnapshot> {
    let remote = list_remote(config).await?;
    let Some((branch, _)) = remote
        .branch_shas
        .iter()
        .find(|(name, _)| name == &config.branch)
        .cloned()
    else {
        return Err(AppError::msg("远端分支不存在"));
    };
    let workdir = TempDir(std::env::temp_dir().join(format!(
        "openwork-git-pull-{}",
        crate::models::new_id()
    )));
    std::fs::create_dir_all(&workdir.0)?;
    let dir = workdir.0.as_path();

    let mut init = Command::new("git");
    init.args(["init", "-q"]).current_dir(dir);
    run_git(&mut init, "初始化本地仓库").await?;

    let mut add_remote = Command::new("git");
    add_remote
        .args(["remote", "add", "origin", &config.repo])
        .current_dir(dir);
    run_git(&mut add_remote, "配置远程仓库").await?;

    let mut fetch = Command::new("git");
    fetch
        .args([
            "fetch",
            "-q",
            "--depth=1",
            "origin",
            &format!("refs/heads/{branch}"),
        ])
        .current_dir(dir);
    apply_auth(&mut fetch, config);
    run_git(&mut fetch, "读取远端分支").await?;

    let mut checkout = Command::new("git");
    checkout
        .args(["checkout", "-q", "--detach", "FETCH_HEAD"])
        .current_dir(dir);
    run_git(&mut checkout, "检出远端内容").await?;

    let mut rev_parse = Command::new("git");
    rev_parse.args(["rev-parse", "HEAD"]).current_dir(dir);
    let commit = run_git(&mut rev_parse, "读取提交标识").await?.trim().to_string();

    let sync_root = dir.join(SYNC_DIR);
    let mut files = Vec::new();
    if sync_root.is_dir() {
        for name in SYNC_CONFIG_FILES {
            let path = sync_root.join(name);
            if path.is_file() {
                files.push((name.to_string(), std::fs::read(&path)?));
            }
        }
        files.extend(collect_skill_files(&sync_root.join("skills"))?);
        files.extend(collect_rule_files(&sync_root.join("rules"))?);
    }
    Ok(RemoteSnapshot { commit, files })
}

pub const SYNC_CONFIG_FILES: [&str; 6] = [
    "models.json",
    "mcp.json",
    "skills.json",
    "rules.json",
    "memo.json",
    "bots.json",
];

fn apply_prefixed_dir(
    target_root: &Path,
    files: &[(String, Vec<u8>)],
    prefix: &str,
) -> AppResult<()> {
    std::fs::create_dir_all(target_root)?;
    if let Ok(entries) = std::fs::read_dir(target_root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
    }
    for (relative, bytes) in files {
        let Some(rest) = relative.strip_prefix(prefix) else {
            continue;
        };
        let mut path = target_root.to_path_buf();
        let mut valid = true;
        for component in Path::new(rest).components() {
            match component {
                Component::Normal(part) => path.push(part),
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if !valid {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, bytes)?;
    }
    Ok(())
}

pub fn apply_skill_files(skills_root: &Path, files: &[(String, Vec<u8>)]) -> AppResult<()> {
    apply_prefixed_dir(skills_root, files, "skills/")
}

pub fn apply_rule_files(rules_root: &Path, files: &[(String, Vec<u8>)]) -> AppResult<()> {
    apply_prefixed_dir(rules_root, files, "rules/")
}

fn collect_prefixed_files(
    root: &Path,
    prefix: &str,
) -> AppResult<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return Ok(out);
    }
    collect_dir(root, root, prefix, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

pub fn collect_skill_files(skills_root: &Path) -> AppResult<Vec<(String, Vec<u8>)>> {
    collect_prefixed_files(skills_root, "skills")
}

pub fn collect_rule_files(rules_root: &Path) -> AppResult<Vec<(String, Vec<u8>)>> {
    collect_prefixed_files(rules_root, "rules")
}

fn collect_dir(
    root: &Path,
    dir: &Path,
    prefix: &str,
    out: &mut Vec<(String, Vec<u8>)>,
) -> AppResult<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|entry| entry.ok())
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_dir(root, &path, prefix, out)?;
        } else if file_type.is_file() {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let rel = rel
                .components()
                .map(|part| part.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            out.push((format!("{prefix}/{rel}"), std::fs::read(&path)?));
        }
    }
    Ok(())
}

const BASELINE_DIR: &str = ".sync-baseline";
const BASELINE_META: &str = ".meta.json";

#[derive(Serialize, Deserialize)]
struct BaselineMeta {
    repo: String,
    branch: String,
    commit: String,
}

pub fn save_sync_baseline(
    config_dir: &Path,
    config: &GitSyncConfig,
    commit: &str,
    files: &[(String, Vec<u8>)],
) -> AppResult<()> {
    let target = config_dir.join(BASELINE_DIR);
    let tmp = config_dir.join(format!(".sync-baseline-tmp-{}", crate::models::new_id()));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    std::fs::create_dir_all(&tmp)?;
    for (relative, bytes) in files {
        let mut path = tmp.clone();
        let mut valid = true;
        for component in Path::new(relative.trim_start_matches('/')).components() {
            match component {
                Component::Normal(part) if !part.to_string_lossy().starts_with('.') => path.push(part),
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if !valid {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
    }
    let meta = BaselineMeta {
        repo: config.repo.clone(),
        branch: config.branch.clone(),
        commit: commit.to_string(),
    };
    std::fs::write(tmp.join(BASELINE_META), serde_json::to_vec(&meta)?)?;
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    std::fs::rename(&tmp, &target)?;
    Ok(())
}

pub fn load_sync_baseline(
    config_dir: &Path,
    config: &GitSyncConfig,
    expected_commit: &str,
) -> Option<Vec<(String, Vec<u8>)>> {
    if expected_commit.is_empty() {
        return None;
    }
    let root = config_dir.join(BASELINE_DIR);
    if !root.is_dir() {
        return None;
    }
    let meta: BaselineMeta = serde_json::from_slice(&std::fs::read(root.join(BASELINE_META)).ok()?).ok()?;
    if meta.repo != config.repo || meta.branch != config.branch || meta.commit != expected_commit {
        return None;
    }
    let mut out = Vec::new();
    collect_baseline_files(&root, &root, &mut out).ok()?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Some(out)
}

fn collect_baseline_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> AppResult<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(|entry| entry.ok()).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_baseline_files(root, &path, out)?;
        } else if file_type.is_file() {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let rel = rel
                .components()
                .map(|part| part.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            out.push((rel, std::fs::read(&path)?));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_repo_and_branch_inputs() {
        assert_eq!(
            normalize_repo("https://github.com/Acme/openwork-config.git").unwrap(),
            "https://github.com/Acme/openwork-config.git"
        );
        assert_eq!(
            normalize_repo("https://gitlab.com/group/sub/cfg/").unwrap(),
            "https://gitlab.com/group/sub/cfg"
        );
        assert_eq!(
            normalize_repo("github.com/Acme/cfg.git").unwrap(),
            "https://github.com/Acme/cfg.git"
        );
        assert_eq!(
            normalize_repo("Acme/cfg").unwrap(),
            "https://github.com/Acme/cfg"
        );
        assert!(normalize_repo("http://git.example.com/a/b").is_err());
        assert!(normalize_repo("https://user:pass@github.com/a/b").is_err());
        assert!(normalize_repo("https://git.example.com/onlyone").is_err());
        assert!(normalize_repo("git@github.com:Acme/cfg.git").is_err());
        assert!(normalize_repo("a/b/c").is_err());
        assert!(normalize_repo("bad repo").is_err());
        assert_eq!(normalize_branch("").unwrap(), "main");
        assert_eq!(normalize_branch(" sync/config ").unwrap(), "sync/config");
        assert!(normalize_branch("-bad").is_err());
        assert!(normalize_branch("a..b").is_err());
    }

    #[test]
    fn derives_repo_display_name() {
        assert_eq!(
            repo_display("https://github.com/Acme/cfg.git"),
            "github.com/Acme/cfg"
        );
        assert_eq!(
            repo_display("https://git.example.com:8443/group/sub/cfg"),
            "git.example.com:8443/group/sub/cfg"
        );
    }

    #[test]
    fn resolves_input_keeps_saved_password_when_blank() {
        let existing = GitSyncConfig {
            username: "old".to_string(),
            password: "saved_token".to_string(),
            sync_key: "saved_sync_key".to_string(),
            email: "old@example.com".to_string(),
            repo: "https://github.com/old/repo".to_string(),
            branch: "main".to_string(),
            auto_sync: true,
            last_sync_commit: "abc".to_string(),
            last_sync_digest: "digest".to_string(),
        };
        let input = GitSyncInput {
            username: "acme".to_string(),
            password: None,
            sync_key: None,
            email: "acme@example.com".to_string(),
            repo: "https://git.example.com/acme/cfg.git".to_string(),
            branch: "sync".to_string(),
            auto_sync: None,
        };
        let config = resolve_input(&input, &existing).unwrap();
        assert_eq!(config.password, "saved_token");
        assert_eq!(config.sync_key, "saved_sync_key");
        assert_eq!(config.repo, "https://git.example.com/acme/cfg.git");
        assert_eq!(config.branch, "sync");
        assert!(config.auto_sync);
        assert!(config.last_sync_commit.is_empty());
        assert!(config.last_sync_digest.is_empty());
        let missing = GitSyncInput {
            username: "acme".to_string(),
            password: Some("  ".to_string()),
            sync_key: None,
            email: "acme@example.com".to_string(),
            repo: "acme/cfg".to_string(),
            branch: "main".to_string(),
            auto_sync: None,
        };
        let existing = GitSyncConfig::default();
        assert!(resolve_input(&missing, &existing).is_err());
    }

    #[test]
    fn collects_skill_files_recursively_skipping_hidden() {
        let dir = std::env::temp_dir().join(format!(
            "openwork-git-skills-{}",
            crate::models::new_id()
        ));
        let skill = dir.join("weekly");
        std::fs::create_dir_all(skill.join("references")).unwrap();
        std::fs::write(skill.join("SKILL.md"), "hello").unwrap();
        std::fs::write(skill.join("references").join("a.md"), "ref").unwrap();
        std::fs::write(skill.join(".hidden"), "skip").unwrap();
        let files = collect_skill_files(&dir).unwrap();
        let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            paths,
            vec!["skills/weekly/SKILL.md", "skills/weekly/references/a.md"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn digest_is_stable_across_order_and_detects_changes() {
        let a = vec![
            ("models.json".to_string(), b"one".to_vec()),
            ("skills/x/SKILL.md".to_string(), b"two".to_vec()),
        ];
        let b = vec![
            ("skills/x/SKILL.md".to_string(), b"two".to_vec()),
            ("models.json".to_string(), b"one".to_vec()),
        ];
        assert_eq!(sync_digest(&a), sync_digest(&b));
        let mut changed = a.clone();
        changed[0].1 = b"other".to_vec();
        assert_ne!(sync_digest(&a), sync_digest(&changed));
    }

    #[test]
    fn apply_skill_files_mirrors_remote_skills_and_keeps_hidden() {
        let root = std::env::temp_dir().join(format!(
            "openwork-git-apply-skills-{}",
            crate::models::new_id()
        ));
        std::fs::create_dir_all(root.join("old-skill")).unwrap();
        std::fs::write(root.join("old-skill").join("SKILL.md"), "old").unwrap();
        std::fs::create_dir_all(root.join(".local")).unwrap();
        std::fs::write(root.join(".local").join("keep"), "keep").unwrap();
        let files = vec![
            ("skills/weekly/SKILL.md".to_string(), b"weekly".to_vec()),
            ("models.json".to_string(), b"{}".to_vec()),
        ];
        apply_skill_files(&root, &files).unwrap();
        assert!(!root.join("old-skill").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("weekly").join("SKILL.md")).unwrap(),
            "weekly"
        );
        assert!(root.join(".local").join("keep").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
