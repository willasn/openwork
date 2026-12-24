use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};

use crate::error::{AppError, AppResult};
use crate::models::Workspace;

pub struct CreatedWorktree {
    pub path: String,
    pub branch: String,
    pub base: Option<String>,
    pub source: String,
}

pub struct RemovedWorktree {
    pub kept_branch: Option<String>,
}

fn git_path(path: &Path) -> String {
    let raw = path.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        // Canonicalized Windows paths carry the `\\?\` verbatim prefix, which git rejects.
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return rest.to_string();
        }
    }
    raw
}

fn run_git(dir: &Path, args: &[&str]) -> Result<Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(git_path(dir))
        .args(args)
        .output()
        .map_err(|error| format!("无法运行 git：{error}"))
}

fn git_error(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let text = if !stderr.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    text.lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .unwrap_or("未知错误")
        .to_string()
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    run_git(
        repo,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .map(|output| output.status.success())
    .unwrap_or(false)
}

/// A workspace is worktree-eligible only when it is a single folder that is
/// itself the root of a Git repository.
pub fn repo_root_for_workspace(workspace: &Workspace) -> Result<PathBuf, String> {
    if workspace.folders.len() != 1 {
        return Err("仅支持单文件夹 Git 仓库工作区".to_string());
    }
    let folder = PathBuf::from(&workspace.folders[0]);
    let canonical = folder
        .canonicalize()
        .map_err(|error| format!("工作区文件夹不可用：{error}"))?;
    if !canonical.is_dir() {
        return Err("工作区文件夹不可用".to_string());
    }
    let output = run_git(&canonical, &["rev-parse", "--show-toplevel"])?;
    if !output.status.success() {
        return Err("当前工作区不是 Git 仓库".to_string());
    }
    let root_raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if root_raw.is_empty() {
        return Err("当前工作区不是 Git 仓库".to_string());
    }
    let root = PathBuf::from(root_raw)
        .canonicalize()
        .map_err(|error| format!("无法访问 Git 仓库根目录：{error}"))?;
    if root != canonical {
        return Err("请将 Git 仓库根目录作为工作区文件夹".to_string());
    }
    Ok(root)
}

pub fn supports_workspace(workspace: &Workspace) -> bool {
    repo_root_for_workspace(workspace).is_ok()
}

fn session_dir_name(session_id: &str) -> String {
    session_id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Copies app-managed chat attachments into the new worktree so attachments
/// selected before the session was created remain readable inside the root.
fn copy_attachments(source_repo: &Path, worktree: &Path) {
    let src = source_repo.join(".openwork").join("attachments");
    if !src.is_dir() {
        return;
    }
    let dst = worktree.join(".openwork").join("attachments");
    if let Err(error) = copy_dir_recursive(&src, &dst) {
        eprintln!("[openwork] failed to copy attachments into worktree: {error}");
    }
}

pub fn create(
    workspace: &Workspace,
    session_id: &str,
    worktrees_root: &Path,
) -> AppResult<CreatedWorktree> {
    let repo = repo_root_for_workspace(workspace).map_err(AppError::msg)?;
    let head = run_git(&repo, &["rev-parse", "--verify", "HEAD"]).map_err(AppError::msg)?;
    if !head.status.success() {
        return Err(AppError::msg("仓库还没有提交，无法创建工作树"));
    }
    let base = match run_git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Ok(output) if output.status.success() => {
            let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if value.is_empty() || value == "HEAD" {
                None
            } else {
                Some(value)
            }
        }
        _ => None,
    };

    let compact: String = session_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    let mut branch = None;
    for len in [8usize, 12, 32] {
        let prefix: String = compact.chars().take(len.min(compact.len())).collect();
        if prefix.is_empty() {
            break;
        }
        let candidate = format!("openwork/{prefix}");
        if !branch_exists(&repo, &candidate) {
            branch = Some(candidate);
            break;
        }
    }
    let branch = branch.ok_or_else(|| AppError::msg("无法生成唯一的工作树分支名"))?;

    std::fs::create_dir_all(worktrees_root)?;
    let root_canonical = worktrees_root
        .canonicalize()
        .map_err(|error| AppError::msg(format!("无法访问工作树目录：{error}")))?;
    let target = root_canonical.join(session_dir_name(session_id));
    if target.exists() {
        return Err(AppError::msg("会话工作树目录已存在，请先清理残留目录"));
    }
    let target_arg = git_path(&target);
    let output = run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-b",
            &branch,
            target_arg.as_str(),
            "HEAD",
        ],
    )
    .map_err(AppError::msg)?;
    if !output.status.success() {
        return Err(AppError::msg(format!(
            "创建工作树失败：{}",
            git_error(&output)
        )));
    }
    let canonical = target
        .canonicalize()
        .map_err(|error| AppError::msg(format!("无法访问新工作树：{error}")))?;
    copy_attachments(&repo, &canonical);
    Ok(CreatedWorktree {
        path: canonical.to_string_lossy().to_string(),
        branch,
        base,
        source: repo.to_string_lossy().to_string(),
    })
}

fn validate_worktree_path(worktrees_root: &Path, raw: &str) -> AppResult<PathBuf> {
    let target = PathBuf::from(raw);
    if target
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(AppError::msg("工作树路径无效"));
    }
    let root = worktrees_root
        .canonicalize()
        .map_err(|error| AppError::msg(format!("无法访问工作树目录：{error}")))?;
    let resolved = if target.exists() {
        target
            .canonicalize()
            .map_err(|error| AppError::msg(format!("无法访问工作树：{error}")))?
    } else {
        target.clone()
    };
    if !resolved.starts_with(&root) {
        return Err(AppError::msg("工作树路径无效"));
    }
    Ok(resolved)
}

pub fn is_dirty(path: &str) -> Result<bool, String> {
    let output = run_git(Path::new(path), &["status", "--porcelain"])?;
    if !output.status.success() {
        return Err(format!("无法检查工作树状态：{}", git_error(&output)));
    }
    Ok(!String::from_utf8_lossy(&output.stdout).trim().is_empty())
}

pub fn remove(
    worktrees_root: &Path,
    source: &str,
    path: &str,
    branch: &str,
    base: Option<&str>,
) -> AppResult<RemovedWorktree> {
    let resolved = validate_worktree_path(worktrees_root, path)?;
    let repo = Path::new(source);
    let repo_exists = repo.is_dir();
    if resolved.exists() {
        if !repo_exists {
            return Err(AppError::msg("原 Git 仓库不存在，无法移除工作树"));
        }
        if is_dirty(&resolved.to_string_lossy()).map_err(AppError::msg)? {
            return Err(AppError::msg(
                "工作树还有未提交的修改（含未跟踪文件），请先提交或清理后再移除",
            ));
        }
        let resolved_arg = git_path(&resolved);
        let output = run_git(repo, &["worktree", "remove", resolved_arg.as_str()])
            .map_err(AppError::msg)?;
        if !output.status.success() {
            return Err(AppError::msg(format!(
                "移除工作树失败：{}",
                git_error(&output)
            )));
        }
    } else if repo_exists {
        let _ = run_git(repo, &["worktree", "prune"]);
    }

    let mut kept_branch = if !branch.is_empty() && repo_exists && branch_exists(repo, branch) {
        Some(branch.to_string())
    } else {
        None
    };
    if let Some(branch_name) = kept_branch.clone() {
        let can_delete = match base.filter(|value| !value.trim().is_empty()) {
            Some(base_name) => run_git(
                repo,
                &[
                    "rev-list",
                    "--count",
                    &format!("{base_name}..{branch_name}"),
                ],
            )
            .map(|output| {
                output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "0"
            })
            .unwrap_or(false),
            None => false,
        };
        if can_delete {
            let output = run_git(repo, &["branch", "-D", &branch_name]).map_err(AppError::msg)?;
            if output.status.success() {
                kept_branch = None;
            }
        }
    }
    Ok(RemovedWorktree { kept_branch })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Workspace;

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(git_path(dir))
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}{}",
            args,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn temp_repo() -> Option<(PathBuf, Workspace, PathBuf)> {
        if Command::new("git").arg("--version").output().is_err() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!(
            "openwork-worktree-test-{}",
            crate::models::new_id()
        ));
        let repo = dir.join("repo");
        let worktrees = dir.join("worktrees");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["config", "user.email", "test@example.com"]);
        git(&repo, &["config", "user.name", "Tester"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        std::fs::write(repo.join("README.md"), "hello\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let workspace = Workspace {
            id: "ws".to_string(),
            name: "repo".to_string(),
            folders: vec![repo.canonicalize().unwrap().to_string_lossy().to_string()],
            icon: "folder".to_string(),
            color: "#000".to_string(),
            pinned: false,
            rule_providers: vec!["openwork".to_string()],
            include_agents: true,
            created_at: String::new(),
            updated_at: String::new(),
        };
        Some((repo, workspace, worktrees))
    }

    #[test]
    fn create_remove_and_dirty_protection() {
        let Some((repo, workspace, worktrees)) = temp_repo() else {
            return;
        };
        assert!(supports_workspace(&workspace));
        let created = create(&workspace, "session-1234", &worktrees).unwrap();
        assert!(created.branch.starts_with("openwork/"));
        let wt = PathBuf::from(&created.path);
        assert!(wt.is_dir());
        assert_eq!(
            std::fs::read_to_string(wt.join("README.md")).unwrap(),
            "hello\n"
        );

        // Uncommitted changes block removal.
        std::fs::write(wt.join("README.md"), "changed\n").unwrap();
        let err = remove(
            &worktrees,
            &created.source,
            &created.path,
            &created.branch,
            created.base.as_deref(),
        )
        .err()
        .expect("dirty worktree should be rejected");
        assert!(err.to_string().contains("未提交"));
        assert!(wt.is_dir());

        // Revert then remove: branch has no commits, so it is cleaned up too.
        std::fs::write(wt.join("README.md"), "hello\n").unwrap();
        let removed = remove(
            &worktrees,
            &created.source,
            &created.path,
            &created.branch,
            created.base.as_deref(),
        )
        .unwrap();
        assert!(removed.kept_branch.is_none());
        assert!(!wt.exists());
        assert!(!branch_exists(&repo, &created.branch));
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    #[test]
    fn committed_branch_is_kept_on_removal() {
        let Some((repo, workspace, worktrees)) = temp_repo() else {
            return;
        };
        let created = create(&workspace, "session-abcd", &worktrees).unwrap();
        let wt = PathBuf::from(&created.path);
        std::fs::write(wt.join("README.md"), "hello\nchange\n").unwrap();
        git(&wt, &["add", "."]);
        git(&wt, &["commit", "-q", "-m", "change"]);
        let removed = remove(
            &worktrees,
            &created.source,
            &created.path,
            &created.branch,
            created.base.as_deref(),
        )
        .unwrap();
        assert_eq!(
            removed.kept_branch.as_deref(),
            Some(created.branch.as_str())
        );
        assert!(branch_exists(&repo, &created.branch));
        assert!(!wt.exists());
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    #[test]
    fn multi_folder_workspace_is_unsupported() {
        let Some((_repo, mut workspace, _worktrees)) = temp_repo() else {
            return;
        };
        workspace.folders.push("/tmp".to_string());
        assert!(!supports_workspace(&workspace));
        assert!(repo_root_for_workspace(&workspace).is_err());
    }

    #[test]
    fn session_roots_follow_worktree_while_context_roots_stay_on_source() {
        let Some((repo, workspace, worktrees)) = temp_repo() else {
            return;
        };
        let db = crate::db::Db::open_in_memory().unwrap();
        let canonical_repo = repo.canonicalize().unwrap();
        let workspace = db
            .create_workspace(
                "repo",
                &[canonical_repo.to_string_lossy().to_string()],
                "folder",
                "#000",
                &["openwork".to_string()],
                true,
            )
            .unwrap();
        assert_eq!(workspace.id, workspace.id);
        let session = db.create_session("新对话", Some(&workspace.id)).unwrap();
        let created = create(&workspace, &session.id, &worktrees).unwrap();
        let session = db
            .set_session_worktree(
                &session.id,
                &created.path,
                &created.branch,
                created.base.as_deref(),
                &created.source,
            )
            .unwrap();
        let roots = crate::agent::session_workspace_roots(&db, &session).unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(
            roots[0].path,
            PathBuf::from(&created.path).canonicalize().unwrap()
        );
        let context_roots = crate::agent::session_source_roots(&db, &session).unwrap();
        assert_eq!(context_roots[0].path, canonical_repo);
        remove(
            &worktrees,
            &created.source,
            &created.path,
            &created.branch,
            created.base.as_deref(),
        )
        .unwrap();
        let cleared = db.clear_session_worktree(&session.id).unwrap();
        assert!(cleared.worktree_path.is_none());
        let restored = crate::agent::session_workspace_roots(&db, &cleared).unwrap();
        assert_eq!(restored[0].path, canonical_repo);
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }
}
