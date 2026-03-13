use std::sync::Arc;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{Connection, MemoryRow, StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct ReadAllMemoriesArgs {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct MemoryItem {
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
pub struct ReadAllMemoriesOutput {
    pub memories: Vec<MemoryItem>,
    pub count: usize,
}

#[derive(Debug, Error)]
pub enum ReadAllMemoriesToolError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct ReadAllMemoriesTool {
    store: Arc<TursoStore>,
}

impl ReadAllMemoriesTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }

    fn normalize_limit(limit: Option<i64>) -> i64 {
        let value = limit.unwrap_or(50);
        value.clamp(1, 100)
    }

    fn map_memory(row: MemoryRow) -> MemoryItem {
        MemoryItem {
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

impl Tool for ReadAllMemoriesTool {
    const NAME: &'static str = "read_all_memories";

    type Error = ReadAllMemoriesToolError;
    type Args = ReadAllMemoriesArgs;
    type Output = ReadAllMemoriesOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Read memories ordered by most recent first.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of memories to return (1-100, default 50)."
                    }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let limit = Self::normalize_limit(args.limit);
        let store = Arc::clone(&self.store);

        let rows = tokio::spawn(async move { store.read_recent_memories(limit).await }).await??;

        let memories: Vec<MemoryItem> = rows.into_iter().map(Self::map_memory).collect();
        Ok(ReadAllMemoriesOutput {
            count: memories.len(),
            memories,
        })
    }
}
