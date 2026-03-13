use std::sync::Arc;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct DeleteMemoryArgs {
    pub memory_id: i64,
}

#[derive(Debug, Serialize)]
pub struct DeleteMemoryOutput {
    pub status: String,
    pub memory_id: i64,
}

#[derive(Debug, Error)]
pub enum DeleteMemoryToolError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct DeleteMemoryTool {
    store: Arc<TursoStore>,
}

impl DeleteMemoryTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }
}

impl Tool for DeleteMemoryTool {
    const NAME: &'static str = "delete_memory";

    type Error = DeleteMemoryToolError;
    type Args = DeleteMemoryArgs;
    type Output = DeleteMemoryOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Delete a memory by ID.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "memory_id": {
                        "type": "integer",
                        "description": "Memory ID to delete."
                    }
                },
                "required": ["memory_id"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        if args.memory_id <= 0 {
            return Err(DeleteMemoryToolError::Validation(
                "memory_id must be a positive integer".to_string(),
            ));
        }

        let memory_id = args.memory_id;
        let store = Arc::clone(&self.store);
        let deleted = tokio::spawn(async move { store.delete_memory(memory_id).await }).await??;

        let status = if deleted { "deleted" } else { "not_found" }.to_string();
        Ok(DeleteMemoryOutput { status, memory_id })
    }
}
