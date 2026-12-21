use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use rmcp::{RoleClient, service::Peer};
use tokio::sync::{oneshot, watch};

use crate::db::Db;
use crate::mcp_manager::McpManager;
use crate::models::WorkspaceRoot;
use crate::terminal::TerminalManager;

pub struct PendingApproval {
    pub task_id: String,
    pub sender: oneshot::Sender<bool>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub workspace: Arc<RwLock<Vec<WorkspaceRoot>>>,
    pub mcp: Peer<RoleClient>,
    pub mcp_servers: McpManager,
    pub skills_root: PathBuf,
    pub approvals: Arc<Mutex<HashMap<String, PendingApproval>>>,
    pub cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    pub terminals: TerminalManager,
}

impl AppState {
    pub fn cancel_approvals_for_task(&self, task_id: &str) {
        let mut guard = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, pending| pending.task_id != task_id);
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

    pub fn respond_approval(&self, approval_id: &str, allow: bool) -> Result<(), String> {
        let pending = {
            let mut guard = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(approval_id)
        };
        let Some(pending) = pending else {
            return Err("审批请求已失效（可能已被处理或任务已结束）".to_string());
        };
        pending
            .sender
            .send(allow)
            .map_err(|_| "任务已结束，审批未送达".to_string())
    }
}
