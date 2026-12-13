use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskProgress {
    pub operation: String,
    pub stage: String,
    pub message: String,
    pub percent: f64,
    pub current: u64,
    pub total: u64,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Clone, Default)]
pub struct ProgressRegistry {
    inner: Arc<Mutex<HashMap<String, TaskProgress>>>,
    channels: Arc<Mutex<HashMap<String, broadcast::Sender<TaskProgress>>>>,
}

impl ProgressRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(&self, server_id: &str) -> broadcast::Receiver<TaskProgress> {
        let mut map = self.channels.lock().unwrap();
        let tx = map
            .entry(server_id.to_string())
            .or_insert_with(|| broadcast::channel(64).0);
        tx.subscribe()
    }

    pub fn get(&self, server_id: &str) -> Option<TaskProgress> {
        self.inner.lock().unwrap().get(server_id).cloned()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &self,
        server_id: &str,
        operation: &str,
        stage: &str,
        message: impl Into<String>,
        percent: f64,
        current: u64,
        total: u64,
        active: bool,
    ) {
        let progress = TaskProgress {
            operation: operation.to_string(),
            stage: stage.to_string(),
            message: message.into(),
            percent: percent.clamp(0.0, 100.0),
            current,
            total,
            active,
            updated_at: Utc::now().to_rfc3339(),
        };
        self.inner
            .lock()
            .unwrap()
            .insert(server_id.to_string(), progress.clone());
        if let Some(tx) = self.channels.lock().unwrap().get(server_id) {
            let _ = tx.send(progress);
        }
    }

    pub fn finish(&self, server_id: &str, operation: &str, message: impl Into<String>) {
        self.update(server_id, operation, "completed", message, 100.0, 1, 1, false);
    }

    pub fn fail(&self, server_id: &str, operation: &str, message: impl Into<String>) {
        self.update(server_id, operation, "failed", message, 0.0, 0, 0, false);
    }
}
