use std::sync::Arc;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct GetMemoryStatsArgs {}

#[derive(Debug, Serialize)]
pub struct MemoryStatsOutput {
    pub total_memories: i64,
    pub unconsolidated: i64,
    pub consolidations: i64,
}

#[derive(Debug, Error)]
pub enum GetMemoryStatsToolError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct GetMemoryStatsTool {
    store: Arc<TursoStore>,
}

impl GetMemoryStatsTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }
}

impl Tool for GetMemoryStatsTool {
    const NAME: &'static str = "get_memory_stats";

    type Error = GetMemoryStatsToolError;
    type Args = GetMemoryStatsArgs;
    type Output = MemoryStatsOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Get counts for total memories, unconsolidated memories, and consolidations."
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
        let stats = tokio::spawn(async move { store.get_memory_stats().await }).await??;
        Ok(MemoryStatsOutput {
            total_memories: stats.total_memories,
            unconsolidated: stats.unconsolidated,
            consolidations: stats.consolidations,
        })
    }
}
