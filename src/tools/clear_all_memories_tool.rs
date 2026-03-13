use std::sync::Arc;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct ClearAllMemoriesArgs {}

#[derive(Debug, Serialize)]
pub struct ClearAllMemoriesOutput {
    pub status: String,
    pub memories_deleted: u64,
    pub consolidations_deleted: u64,
    pub processed_files_deleted: u64,
}

#[derive(Debug, Error)]
pub enum ClearAllMemoriesToolError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct ClearAllMemoriesTool {
    store: Arc<TursoStore>,
}

impl ClearAllMemoriesTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }
}

impl Tool for ClearAllMemoriesTool {
    const NAME: &'static str = "clear_all_memories";

    type Error = ClearAllMemoriesToolError;
    type Args = ClearAllMemoriesArgs;
    type Output = ClearAllMemoriesOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Delete all memories, consolidations, and processed file records."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, _args: Self::Args) -> Result<Self::Output, Self::Error> {
        let store = Arc::clone(&self.store);
        let result = tokio::spawn(async move { store.clear_all().await }).await??;

        Ok(ClearAllMemoriesOutput {
            status: "cleared".to_string(),
            memories_deleted: result.memories_deleted,
            consolidations_deleted: result.consolidations_deleted,
            processed_files_deleted: result.processed_files_deleted,
        })
    }
}
