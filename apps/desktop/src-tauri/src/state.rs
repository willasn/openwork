use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use rmcp::{RoleClient, service::Peer};
use tokio::sync::{oneshot, watch};

use crate::config::ConfigStore;
use crate::db::Db;
use crate::mcp_manager::McpManager;
use crate::models::WorkspaceRoot;
use crate::permissions::PermissionStore;
use crate::process::ProcessManager;
use crate::terminal::TerminalManager;

#[derive(Debug, Clone)]
pub struct ApprovalReply {
    pub allow: bool,
    pub remember: Option<String>,
}

pub struct PendingApproval {
    pub task_id: String,
    pub sender: oneshot::Sender<ApprovalReply>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub config: ConfigStore,
    pub workspace: Arc<RwLock<Vec<WorkspaceRoot>>>,
    pub mcp: Peer<RoleClient>,
    pub mcp_servers: McpManager,
    pub skills_root: PathBuf,
    pub rules_root: PathBuf,
    pub memory_root: PathBuf,
    pub snapshots_root: PathBuf,
    pub screenshots_root: PathBuf,
    pub attachments_root: PathBuf,
    pub worktrees_root: PathBuf,
    pub approvals: Arc<Mutex<HashMap<String, PendingApproval>>>,
    pub cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    pub steers: Arc<Mutex<HashMap<String, Vec<String>>>>,
    pub unattended: Arc<Mutex<HashSet<String>>>,
    pub aborts: Arc<Mutex<HashMap<String, String>>>,
    pub routine_runs: Arc<Mutex<HashSet<String>>>,
    pub terminals: TerminalManager,
    pub processes: ProcessManager,
    pub permissions: PermissionStore,
    pub quitting: Arc<AtomicBool>,
}

impl AppState {
    pub fn cancel_approvals_for_task(&self, task_id: &str) {
        let remaining = {
            let mut guard = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.retain(|_, pending| pending.task_id != task_id);
            guard.len()
        };
        crate::notify::sync_badge(remaining);
    }

    /// Drops pending approvals for a task and returns their ids so callers can notify the UI.
    pub fn take_approvals_for_task(&self, task_id: &str) -> Vec<String> {
        let mut guard = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        let ids: Vec<String> = guard
            .iter()
            .filter(|(_, pending)| pending.task_id == task_id)
            .map(|(id, _)| id.clone())
            .collect();
        guard.retain(|_, pending| pending.task_id != task_id);
        let remaining = guard.len();
        drop(guard);
        crate::notify::sync_badge(remaining);
        ids
    }

    pub fn register_cancel(&self, task_id: &str) -> watch::Receiver<bool> {
        let (sender, receiver) = watch::channel(false);
        let mut guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(task_id.to_string(), sender);
        receiver
    }

    pub fn unregister_cancel(&self, task_id: &str) {
        let mut guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(task_id);
    }

    pub fn cancel_task(&self, task_id: &str) -> bool {
        let guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        match guard.get(task_id) {
            Some(sender) => {
                let _ = sender.send_replace(true);
                true
            }
            None => false,
        }
    }

    pub fn is_task_cancelled(&self, task_id: &str) -> bool {
        let guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(task_id)
            .map(|sender| *sender.borrow())
            .unwrap_or(false)
    }

    pub fn push_steer(&self, task_id: &str, content: String) {
        let mut guard = self.steers.lock().unwrap_or_else(|e| e.into_inner());
        guard.entry(task_id.to_string()).or_default().push(content);
    }

    pub fn take_steers(&self, task_id: &str) -> Vec<String> {
        let mut guard = self.steers.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(task_id).unwrap_or_default()
    }

    pub fn clear_steers(&self, task_id: &str) {
        let mut guard = self.steers.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(task_id);
    }

    pub fn mark_unattended(&self, task_id: &str) {
        self.unattended
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(task_id.to_string());
    }

    pub fn is_unattended(&self, task_id: &str) -> bool {
        self.unattended
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(task_id)
    }

    pub fn clear_unattended(&self, task_id: &str) {
        self.unattended
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(task_id);
        self.aborts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(task_id);
    }

    pub fn abort_task(&self, task_id: &str, reason: String) {
        self.aborts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(task_id.to_string(), reason);
    }

    pub fn take_task_abort(&self, task_id: &str) -> Option<String> {
        self.aborts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(task_id)
    }

    pub fn try_begin_routine_run(&self, routine_id: &str) -> bool {
        self.routine_runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(routine_id.to_string())
    }

    pub fn finish_routine_run(&self, routine_id: &str) {
        self.routine_runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(routine_id);
    }

    pub fn is_routine_running(&self, routine_id: &str) -> bool {
        self.routine_runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(routine_id)
    }

    pub fn respond_approval(
        &self,
        approval_id: &str,
        allow: bool,
        remember: Option<&str>,
    ) -> Result<(), String> {
        let pending = {
            let mut guard = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
            let pending = guard.remove(approval_id);
            let remaining = guard.len();
            drop(guard);
            crate::notify::sync_badge(remaining);
            pending
        };
        let Some(pending) = pending else {
            return Err("审批请求已失效（可能已被处理或任务已结束）".to_string());
        };
        pending
            .sender
            .send(ApprovalReply {
                allow,
                remember: remember.map(str::to_string),
            })
            .map_err(|_| "任务已结束，审批未送达".to_string())
    }
}
