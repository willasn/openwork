use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use rmcp::{RoleClient, service::Peer};
use tokio::sync::oneshot;

use crate::db::Db;

pub struct PendingApproval {
    pub task_id: String,
    pub sender: oneshot::Sender<bool>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub workspace: Arc<RwLock<PathBuf>>,
    pub mcp: Peer<RoleClient>,
    pub approvals: Arc<Mutex<HashMap<String, PendingApproval>>>,
}

impl AppState {
    pub fn cancel_approvals_for_task(&self, task_id: &str) {
        let mut guard = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, pending| pending.task_id != task_id);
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
