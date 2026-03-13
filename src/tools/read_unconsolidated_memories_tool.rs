use std::sync::Arc;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{Connection, MemoryRow, StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct ReadUnconsolidatedMemoriesArgs {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct UnconsolidatedMemory {
    pub id: i64,
    pub source: String,
    pub summary: String,
    pub entities: Vec<String>,
    pub topics: Vec<String>,
    pub importance: f64,
    pub connections: Vec<Connection>,
    pub created_at: String,
    pub consolidated: bool,
}

#[derive(Debug, Serialize)]
pub struct ReadUnconsolidatedMemoriesOutput {
    pub memories: Vec<UnconsolidatedMemory>,
    pub count: usize,
}

#[derive(Debug, Error)]
pub enum ReadUnconsolidatedMemoriesToolError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct ReadUnconsolidatedMemoriesTool {
    store: Arc<TursoStore>,
}

impl ReadUnconsolidatedMemoriesTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }

    fn normalize_limit(limit: Option<i64>) -> i64 {
        let value = limit.unwrap_or(10);
        value.clamp(1, 50)
    }

    fn map_memory(row: MemoryRow) -> UnconsolidatedMemory {
        UnconsolidatedMemory {
            id: row.id,
            source: row.source,
            summary: row.summary,
            entities: row.entities,
            topics: row.topics,
            importance: row.importance,
            connections: row.connections,
            created_at: row.created_at,
            consolidated: row.consolidated,
        }
    }
}

impl Tool for ReadUnconsolidatedMemoriesTool {
    const NAME: &'static str = "read_unconsolidated_memories";

    type Error = ReadUnconsolidatedMemoriesToolError;
    type Args = ReadUnconsolidatedMemoriesArgs;
    type Output = ReadUnconsolidatedMemoriesOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Read unconsolidated memories ordered by most recent first.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of memories to return (1-50, default 10)."
                    }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let limit = Self::normalize_limit(args.limit);
        let store = Arc::clone(&self.store);

        let rows = tokio::spawn(async move { store.read_unconsolidated_memories(limit).await })
            .await??;

        let memories: Vec<UnconsolidatedMemory> = rows.into_iter().map(Self::map_memory).collect();
        Ok(ReadUnconsolidatedMemoriesOutput {
            count: memories.len(),
            memories,
        })
    }
}
