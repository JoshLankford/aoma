use std::sync::Arc;

use chrono::Utc;
use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{NewMemory, StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct StoreMemoryArgs {
    pub raw_text: String,
    pub summary: String,
    pub entities: Vec<String>,
    pub topics: Vec<String>,
    pub importance: f64,
    pub source: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StoreMemoryOutput {
    pub memory_id: i64,
    pub status: String,
    pub summary: String,
}

#[derive(Debug, Error)]
pub enum StoreMemoryToolError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct StoreMemoryTool {
    store: Arc<TursoStore>,
}

impl StoreMemoryTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }

    fn normalize_importance(value: f64) -> f64 {
        value.clamp(0.0, 1.0)
    }
}

impl Tool for StoreMemoryTool {
    const NAME: &'static str = "store_memory";

    type Error = StoreMemoryToolError;
    type Args = StoreMemoryArgs;
    type Output = StoreMemoryOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Store a processed memory in the database.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "raw_text": {
                        "type": "string",
                        "description": "Original source content or detailed extracted description."
                    },
                    "summary": {
                        "type": "string",
                        "description": "Concise 1-2 sentence summary."
                    },
                    "entities": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Key entities: people, companies, concepts, products, locations."
                    },
                    "topics": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "2-4 topic tags."
                    },
                    "importance": {
                        "type": "number",
                        "description": "Importance score from 0.0 to 1.0."
                    },
                    "source": {
                        "type": "string",
                        "description": "Optional source identifier (filename, URL, etc)."
                    }
                },
                "required": ["raw_text", "summary", "entities", "topics", "importance"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let summary = args.summary.clone();
        let new_memory = NewMemory {
            source: args.source.unwrap_or_default(),
            raw_text: args.raw_text,
            summary: args.summary,
            entities: args.entities,
            topics: args.topics,
            importance: Self::normalize_importance(args.importance),
            created_at: Utc::now().to_rfc3339(),
        };

        let store = Arc::clone(&self.store);
        let memory_id = tokio::spawn(async move { store.store_memory(new_memory).await }).await??;

        Ok(StoreMemoryOutput {
            memory_id,
            status: "stored".to_string(),
            summary,
        })
    }
}
